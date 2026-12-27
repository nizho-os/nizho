.pragma library
// Colours of the Ribbon widgets (the Nizho look of the desktop widgets). Values come from the approved stills
// (design direction A "Paper", with B "Tide" as the receded state, 18 Dec 2026). Every colour is solid: no
// alpha, blur or glow, so text never changes with what is behind a card.
// Sources: text and accent from nizho-shell-common theme.rs and desktop/Nizho*.colors; neutrals from Radix
// Colors Sage 3.0.0; the "on" tile from the approved quick settings; camera/mic/screen from the approved
// privacy dot colours.

var radius = 20
var edgeWidth = 1

// Text, accent and state colours, shared by Paper and Tide.
var base = {
    light: { hi: "#111111", lo: "#5C5C5C", acct: "#0B6E4B", mark: "#0E8A5F", today: "#0B6E4B", onacc: "#FFFFFF",
             on: "#D8EFE7", onfg: "#0B6E4B", onh: "#C6E6DA", onp: "#B3DBCC",
             warn: "#B45309", danger: "#B42318", focus: "#0E8A5F",
             cam: "#3FBF7F", mic: "#F0A63A", scr: "#4F8FE0", ink: "#111111", inkfg: "#FFFFFF" },
    dark:  { hi: "#F1F1F1", lo: "#A6A6A6", acct: "#6AC7A2", mark: "#4DB491", today: "#4DB491", onacc: "#07080E",
             on: "#26413C", onfg: "#8BD8B6", onh: "#30514A", onp: "#3A6058",
             warn: "#FBBF5C", danger: "#FF8074", focus: "#4DB491",
             cam: "#3FBF7F", mic: "#F0A63A", scr: "#4F8FE0", ink: "#F1F1F1", inkfg: "#111111" }
}

// Paper: the card and its tiles while the desktop is in front.
var paper = {
    light: { sf: "#FFFFFF", edge: "#D7DAD9", edgeh: "#6F7572", sep: "#E6E9E8",
             tile: "#EEF1F0", tileh: "#E0E4E2", tilep: "#D2D7D4", track: "#E6E9E8", sel: "#EEF1F0" },
    dark:  { sf: "#1B1D22", edge: "#33363D", edgeh: "#6A707B", sep: "#2A2D34",
             tile: "#272A30", tileh: "#33373F", tilep: "#3F444D", track: "#33363D", sel: "#2A2D34" }
}

// The approved light-look dot colours are too pale for 3:1 on white; these are the same hues darkened in
// OKLCH only as far as 3:1 on the card and its tiles needs (the stills did the same, test-ribbon-tokens.py
// checks it). The dark look uses the approved colours as they are.
var dotsLight = { cam: "#019F61", mic: "#C17A00", scr: "#4C8CDD" }

// Tide lightness and chroma per surface, tinted to the wallpaper's hue (OKLCH): the receded card.
var tideLC = {
    light: { sf: [0.935, 0.030], edge: [0.820, 0.036], edgeh: [0.610, 0.040], sep: [0.880, 0.032],
             tile: [0.890, 0.032], tileh: [0.855, 0.034], tilep: [0.820, 0.036], track: [0.860, 0.030],
             sel: [0.890, 0.032] },
    dark:  { sf: [0.255, 0.040], edge: [0.340, 0.044], edgeh: [0.540, 0.046], sep: [0.315, 0.042],
             tile: [0.315, 0.042], tileh: [0.360, 0.044], tilep: [0.400, 0.046], track: [0.360, 0.040],
             sel: [0.315, 0.042] }
}
// edgeh (the hovered card's edge) is darker (light) and lighter (dark) than in the stills: their values gave
// 2.7:1 and 2.4:1 on some wallpaper hues; these reach 3:1 on every hue (test-ribbon-tokens.py sweeps them).
// Hue of the default Ribbon wallpaper under the widget column (measured on the Day and Night pictures).
var defaultHue = { light: 213.93, dark: 199.27 }

// ---- colour maths (sRGB <-> OKLCH, https://bottosson.github.io/posts/oklab/) ----

function _lin(c) { c /= 255; return c <= 0.04045 ? c / 12.92 : Math.pow((c + 0.055) / 1.055, 2.4) }
function _gam(c) { c = c <= 0.0031308 ? 12.92 * c : 1.055 * Math.pow(c, 1 / 2.4) - 0.055; return c * 255 }
function _hex(r, g, b) {
    function h(v) { v = Math.max(0, Math.min(255, Math.round(v))); return (v < 16 ? "0" : "") + v.toString(16).toUpperCase() }
    return "#" + h(r) + h(g) + h(b)
}

function fromOklch(L, C, H) {
    var a = C * Math.cos(H * Math.PI / 180), b = C * Math.sin(H * Math.PI / 180)
    var l = Math.pow(L + 0.3963377774 * a + 0.2158037573 * b, 3)
    var m = Math.pow(L - 0.1055613458 * a - 0.0638541728 * b, 3)
    var s = Math.pow(L - 0.0894841775 * a - 1.2914855480 * b, 3)
    var r = 4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s
    var g = -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s
    var bl = -0.0041960863 * l - 0.7034186147 * m + 1.7076147010 * s
    function c(v) { return _gam(Math.min(1, Math.max(0, v))) }
    return _hex(c(r), c(g), c(bl))
}

// Hue (degrees) of an sRGB colour "#RRGGBB" in OKLCH.
function hueOf(hex) {
    var r = _lin(parseInt(hex.substr(1, 2), 16)), g = _lin(parseInt(hex.substr(3, 2), 16)), b = _lin(parseInt(hex.substr(5, 2), 16))
    var l = Math.cbrt(0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b)
    var m = Math.cbrt(0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b)
    var s = Math.cbrt(0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b)
    var A = 1.9779984951 * l - 2.4285922050 * m + 0.4505937099 * s
    var B = 0.0259040371 * l + 0.7827717662 * m - 0.8086757660 * s
    return ((Math.atan2(B, A) * 180 / Math.PI) % 360 + 360) % 360
}

// The hue a receded card takes from the wallpaper's main colour ("" when it is not known): undefined, which gives
// the default wallpaper's, when there is none or it is a grey, whose hue says nothing.
function tintHue(hex) {
    if (!/^#[0-9a-fA-F]{6}$/.test(hex))
        return undefined
    var c = [1, 3, 5].map(function (i) { return parseInt(hex.substr(i, 2), 16) })
    return Math.max.apply(null, c) - Math.min.apply(null, c) < 16 ? undefined : hueOf(hex)
}

// WCAG 2.2 contrast of two "#RRGGBB" colours.
function contrast(a, b) {
    function lum(h) {
        return 0.2126 * _lin(parseInt(h.substr(1, 2), 16)) + 0.7152 * _lin(parseInt(h.substr(3, 2), 16))
             + 0.0722 * _lin(parseInt(h.substr(5, 2), 16))
    }
    var x = lum(a), y = lum(b)
    return (Math.max(x, y) + 0.05) / (Math.min(x, y) + 0.05)
}

// ---- tokens ----

function _copy(o) { var r = {}; for (var k in o) r[k] = o[k]; return r }

// All colours of a card. dark: the dark look. recede: an app has the focus, so the card takes the Tide tint of
// the wallpaper (hue in degrees; the default Ribbon wallpaper's when not given) and its accent marks go neutral.
// The camera, microphone and screen dots never change when the card recedes: a live capture indicator must not
// grey out (Android CDD 9.8.2, BUILD-PLAN privacy rule 1).
function tokens(dark, recede, hue) {
    var mode = dark ? "dark" : "light"
    var t = _copy(base[mode])
    var p = paper[mode]
    for (var k in p) t[k] = p[k]
    if (!dark) { t.cam = dotsLight.cam; t.mic = dotsLight.mic; t.scr = dotsLight.scr }
    if (!recede)
        return t
    var h = (hue === undefined || hue === null || isNaN(hue)) ? defaultHue[mode] : hue
    var lc = tideLC[mode]
    for (var s in lc) t[s] = fromOklch(lc[s][0], lc[s][1], h)
    t.lo = dark ? "#BDBDBD" : "#474747"   // captions one step stronger on the tinted tiles
    t.mark = t.lo; t.acct = t.lo; t.today = t.tilep
    t.on = t.tilep; t.onfg = t.hi; t.onh = t.tilep; t.onp = t.tilep; t.onacc = t.hi
    if (!dark) t.warn = "#934508"
    return t
}
