// The Nizho look: every colour, size and timing lives here (and in Frame.qml, pages.js).
// The face is the Plasma window colour (the bar's colour source); the accent follows the Plasma
// highlight through accentOf, falling back to Nizho green. Solid colours only.
import QtQuick
import "accent.js" as A
import "../../Contour.js" as Contour

QtObject {
    id: look
    property SystemPalette pal: SystemPalette { colorGroup: SystemPalette.Active }

    readonly property color face: pal.window
    readonly property color ink: pal.windowText
    // a solid edge colour: the ink blended 20 % into the face (no alpha in the result)
    readonly property color edge: Qt.tint(pal.window, Qt.rgba(pal.windowText.r, pal.windowText.g, pal.windowText.b, 0.2))
    function blend(k) { return Qt.tint(pal.window, Qt.rgba(pal.windowText.r, pal.windowText.g, pal.windowText.b, k)) }
    // second text, the line behind a progress line and under the pointer: solid blends of ink and face
    readonly property color ink2: blend(0.66)
    readonly property color track: blend(0.13)
    readonly property color hover: blend(0.07)
    readonly property string serif: "Noto Serif"
    readonly property color accent: A.accentOf(Math.round(pal.highlight.r * 255) + "," + Math.round(pal.highlight.g * 255) + "," + Math.round(pal.highlight.b * 255))

    readonly property var geo: ({
        tabHalfW: 150, tideDepth: 32, tideShoulder: 34, tideCorner: 12,
        openHalfW: 460, openDepth: 352, openShoulder: 14, openCorner: 26, hillMax: 15
    })
    // The sizes for a screen `room` logical px wide. The open panel keeps its size while it fits; on a
    // narrower screen (a small one at 150 or 200 %) it takes the width less 12 px at each side.
    function geoFor(room) {
        if (!(room > 0) || room >= 2 * (geo.openHalfW + geo.openShoulder)) return geo
        return Object.assign({}, geo, { openHalfW: Math.max(geo.tabHalfW, Math.floor(room / 2) - 12 - geo.openShoulder) })
    }
    // The line at rest (Rest=always): width w, or musicW while something plays, h high, with a rim of the
    // face around it when it lies over windows. Window winW x winH: whole device pixels at 100 to 200 %.
    readonly property var line: ({ w: 96, musicW: 200, h: 3, winW: 204, winH: 4 })
    // outline rendering: "curve" (Qt curve renderer) or "geometry"; samples > 1 draws the shape through an MSAA layer
    readonly property string renderer: "geometry"
    readonly property int samples: 4
    // kind "spring": the shell steps damped springs (swellK/openK); "measure" would use timed tweens
    readonly property var timing: ({
        kind: "spring",
        swellK: 225, swellRatio: 0.85, openK: 230, openRatio: 1.0,
        hoverOpenMs: 300, hoverCloseMs: 250, fadeMs: 150, pushStayMs: 4000
    })

    // The outline of the frame: kind "shape" is the whole morph (p 0 tab .. 1 panel, depth d), kind
    // "tab" is the tab alone (the input mask while the panel is shut). `m` (0..1) is the shell's measure
    // value; this look does not use it. Points are in window coordinates, centre cx, snapped to 1/dpr.
    // `g` is what geoFor() gave for the screen.
    function outline(kind, p, d, m, dpr, cx, g) {
        if (kind === "tab") return Contour.tide(g.tabHalfW, g.tideDepth, g.tideShoulder, dpr, cx)
        return Contour.shape(g, p, d, dpr, cx)
    }
    // Window sizes in logical px: { compact: {w, h}, open: {w, h} }
    function bounds(g) { return Contour.bounds(g) }
}
