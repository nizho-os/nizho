// The Nizho look: every colour, size and timing lives here (and in Frame.qml, pages.js).
// With Nizho's own two colour schemes the face is Crest's own warm one, light or dark; with any other scheme
// it is that scheme's window colour. The accent follows the Plasma highlight through accentOf, falling back
// to Nizho green. Solid colours only.
import QtQuick
import "accent.js" as A
import "pages.js" as Pages
import "../../Contour.js" as Contour

QtObject {
    id: look
    property SystemPalette pal: SystemPalette { colorGroup: SystemPalette.Active }

    // the window colours of desktop/Nizho.colors and NizhoLight.colors
    function own(w) { return Qt.colorEqual(w, "#f6f7f9") ? 1 : Qt.colorEqual(w, "#17191d") ? 2 : 0 }
    property color window: pal.window          // (the tests put in colours of their own)
    property color windowInk: pal.windowText
    property color highlight: pal.highlight
    readonly property int warm: own(window)
    readonly property color face: warm ? ["#faf9f6", "#171a19"][warm - 1] : window
    readonly property color ink: warm ? ["#1a1d1c", "#f1f0ec"][warm - 1] : windowInk
    // a solid edge colour: the ink blended 20 % into the face (no alpha in the result)
    readonly property color edge: blend(0.2)
    function blend(k) { return Qt.tint(face, Qt.rgba(ink.r, ink.g, ink.b, k)) }
    // any colour, so much of it in the face: solid as well
    function mix(colour, k) { var c = Qt.color(colour); return Qt.tint(face, Qt.rgba(c.r, c.g, c.b, k)) }
    // second text, the line behind a progress line and under the pointer: solid blends of ink and face
    readonly property color ink2: blend(0.66)
    readonly property color track: blend(0.115)
    readonly property color hover: blend(0.07)
    readonly property real hairInk: 0.125
    readonly property color hair: blend(hairInk)       // a line that only divides, as light as in the drawing (V9)
    // a line that carries meaning without words: as light as 3:1 against the face allows (WCAG 1.4.11)
    readonly property color rail: {
        var rgb = function (c) { return [c.r, c.g, c.b].map(function (v) { return Math.round(v * 255) }) }
        var under = A.luminance(rgb(face)) + 0.05
        for (var k = 0.3; k < 1; k += 0.01) { var c = blend(k), l = A.luminance(rgb(c)) + 0.05; if (Math.max(l, under) / Math.min(l, under) >= 3) return c }
        return ink
    }
    // While the screen is shared or recorded, are the names and icons of apps hidden that Home and System list by memory?
    property var hideApps: ({ home: true, system: false })
    readonly property string serif: "Noto Serif"
    readonly property string mono: "JetBrains Mono"
    // the battery is low: `warn` of the design system, for light and dark
    readonly property color warn: face.hslLightness < 0.5 ? "#fbbf5c" : "#b45309"
    // the sign that something listens or watches, in the strip of Home: the orange of the drawing (31-crest-home)
    readonly property color live: face.hslLightness < 0.5 ? "#f0a45d" : "#a8590c"
    readonly property color accent: accentOn(highlight, face)
    // Nizho's green is #3ad19a on a dark face and the darker #0e8a5f on a light one. Any other colour is left as it
    // is on a dark face, and darkened on a light one until it stands out 3:1, as lines and rings must (WCAG 1.4.11).
    function accentOn(colour, face) {
        var rgb = function (c) { return [Math.round(c.r * 255), Math.round(c.g * 255), Math.round(c.b * 255)] }
        var own = rgb(colour)
        var ours = own.join() === "77,180,145"
        if (face.hslLightness < 0.5) return ours ? "#3ad19a" : A.accentOf(own.join())
        if (ours) return "#0e8a5f"
        var light = A.luminance(rgb(face)) + 0.05
        for (var i = 0; i < 100 && light / (A.luminance(own) + 0.05) < 3; i++) own = own.map(function (v) { return Math.floor(v * 0.96) })
        return A.hex(own)
    }

    // startHalfW: the tab grows out of a place this wide, the line at rest while something plays.
    readonly property var geo: ({
        tabHalfW: 150, startHalfW: 100, tideDepth: 32, tideShoulder: 34, tideShoulderR: 14, tideCorner: 22, tideCornerR: 15,
        tideHill: 6, tideHillAt: 22, tideHillW: 36,
        openHalfW: 460, openDepth: 352, openShoulder: 14, openCorner: 26, hillMax: 15, hillW: 52, hillFrom: 0.72, pageDepth: 284,
        unit: 1
    })
    // The open panel is as in the drawing, 920 x 352, on a screen it takes at most this share of; on any other it is
    // 11/12 of that in every part, 843 x 323. The tab is the same on both.
    readonly property real openShare: 0.44
    readonly property var smaller: {
        var u = 11 / 12, g = Object.assign({}, geo, { unit: u, openHalfW: 421.5, openDepth: 323 })
        ;["openShoulder", "openCorner", "hillMax", "hillW", "pageDepth"].forEach(function (k) { g[k] = geo[k] * u })
        return g
    }
    // The sizes for a screen `room` logical px wide, and in `page` those its pages are laid out in before they are drawn
    // `unit` times as large. The panel keeps its size while it fits; on a narrower screen (a small one at 200 %) it takes
    // the width less 12 px at each side.
    function geoFor(room) {
        var g = room > 0 && 2 * geo.openHalfW > openShare * room ? smaller : geo, half = g.openHalfW, wide = geo.openHalfW
        if (room > 0 && room < 2 * (half + g.openShoulder)) {
            half = Math.max(g.tabHalfW, Math.floor(room / 2 - 12 - g.openShoulder))
            wide = half / g.unit
        }
        return Object.assign({}, g, { openHalfW: half, page: Object.assign({}, geo, { openHalfW: wide }) })
    }
    // The line at rest (Rest=always): width w, or musicW while something plays, h high, with a rim of the
    // face around it, both in boxH. On the bar the line ends where the bar ends and the rim lies below that edge,
    // so the line has the bar above it and the rim under it, whatever window is there. Window winW x winH: whole
    // device pixels at 100 to 200 %.
    readonly property var line: ({ w: 96, musicW: 200, h: 3, boxH: 4, winW: 204, winH: 8 })
    // outline rendering: "curve" (Qt curve renderer) or "geometry"; samples > 1 draws the shape through an MSAA layer
    readonly property string renderer: "geometry"
    readonly property int samples: 4
    // kind "spring": the shell steps springs without overshoot; "measure" would use timed tweens. Durations
    // in s: things that come, that go, pages and songs, small things, a button held.
    readonly property var timing: ({
        kind: "spring",
        comeS: 0.5, goS: 0.4, pageS: 0.4, smallS: 0.25, pressS: 0.15, leanPx: 3, coverWaitMs: 300,
        hoverOpenMs: 300, hoverCloseMs: 250, fadeMs: 150, pushStayMs: 4000, pushOpenMs: 300
    })

    // In the open panel, `w` wide: how wide the picture on Home is, and where the one column of text starts, there
    // (p 1) and in the tab (p 0). The picture pushes it. `w` as the page sees it, the place in px of the window.
    function pictureW(w) { return Math.round(w * 404 / 920) }
    function column(p, w, unit) { return 44 + ((pictureW(w) + 33) * (unit || 1) - 44) * p }

    // The strip: the pages there are, the first icon's centre from the panel's left wall, the way to the next one.
    property var pages: Pages.pages     // (the tests put in pages of their own)
    readonly property int tabFirst: 44
    readonly property int tabStep: 48
    // "Show top bar": words where the panel has its full width, an icon on a narrow screen
    function barButtonW(room) { return room < 800 ? 40 : 116 }
    readonly property int barButtonGap: 75      // from the panel's right wall

    // The outline of the frame: kind "shape" is the whole morph (p 0 tab .. 1 panel, depth d), kind
    // "tab" is the tab alone (the input mask while the panel is shut). `m` (0..1) is the shell's measure
    // value; this look does not use it. Points are in window coordinates, centre cx, snapped to 1/dpr.
    // `g` is what geoFor() gave for the screen, `page` the place in the strip that the hill is under, `half` the
    // tab's half width now.
    function outline(kind, p, d, m, dpr, cx, g, page, half) {
        if (kind === "tab") return Contour.shape(g, 0, g.tideDepth, dpr, cx)
        return Contour.shape(half === undefined ? g : Object.assign({}, g, { tabHalfW: half }), p, d, dpr, cx, false, (tabFirst + tabStep * (page || 0)) * g.unit)
    }
    // Window sizes in logical px: { compact: {w, h}, open: {w, h} }
    function bounds(g) { return Contour.bounds(g) }
}
