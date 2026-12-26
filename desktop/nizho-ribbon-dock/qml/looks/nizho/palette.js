// Ribbon Dock, Nizho look: the two palettes.
//
// Dark (D) is from the approved still ribbon-dock-v2.png: flat areas of the reference behind it,
// as solid fills. Light (L) is from the same still's light variant (same hue, lightness mirrored,
// indicator colours darkened to pass 3:1); the dock stays dark by default and Light is a setting.
// The mark names which Nizho mark file suits the palette. Values are copied unchanged.
.pragma library

var D = {
    surf: "#041819", edge: "#5E8081", lobe: "#02221D", fold: "#1E5244",
    pill: "#03221E", pilledge: "#1E5244", cur: "#124D3C", curedge: "#3C8770",
    cell: "#082622", celledge: "#153130", ink: "#ECF3F3", ink2: "#9DB3AD",
    run: "#9DB3AD", focus: "#4DB491", attn: "#F67400", plate: "#0F3A32", hover: "#5E9384",
    menu: "#0A2421", menuedge: "#2A5A4F", sep: "#1A3A35", mark: "dark"
};

var L = {
    surf: "#D8E6E6", edge: "#93B2B3", lobe: "#C2D6D1", fold: "#9CB2AE",
    pill: "#CFE2DE", pilledge: "#9CB2AE", cur: "#9EC4B5", curedge: "#357D67",
    cell: "#CDDFDC", celledge: "#9BABAA", ink: "#10201D", ink2: "#4F635E",
    run: "#4F635E", focus: "#357D67", attn: "#B85600", plate: "#A8C4BC", hover: "#5F7A73",
    menu: "#CFE0DD", menuedge: "#9CB2AE", sep: "#C1D4D0", mark: "light"
};

// ---- the user's accent: the dock takes it for what is "the current thing" (focus ring, in-use bar, current cell, hover plate).
// With no accent set the approved colours above stay as they are. The accent is moved only as far as it has to be so
// that the ring and the bar keep 3:1 against the pill (WCAG 1.4.11); the rest is mixed from it and the pill colour.
function hex2rgb(h) { return [parseInt(h.substr(1, 2), 16), parseInt(h.substr(3, 2), 16), parseInt(h.substr(5, 2), 16)]; }
function rgb2hex(c) {
    return "#" + c.map(function (v) { v = Math.max(0, Math.min(255, Math.round(v))); return (v < 16 ? "0" : "") + v.toString(16); }).join("");
}
function mix(a, b, t) {            // t of b over a
    var x = hex2rgb(a), y = hex2rgb(b);
    return rgb2hex([x[0] + (y[0] - x[0]) * t, x[1] + (y[1] - x[1]) * t, x[2] + (y[2] - x[2]) * t]);
}
function lum(h) {
    var c = hex2rgb(h).map(function (v) { v /= 255; return v <= 0.03928 ? v / 12.92 : Math.pow((v + 0.055) / 1.055, 2.4); });
    return 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
}
function contrast(a, b) { var x = lum(a), y = lum(b); return (Math.max(x, y) + 0.05) / (Math.min(x, y) + 0.05); }
function accented(base, accent) {
    if (!accent || !/^#[0-9a-fA-F]{6}$/.test(accent)) return base;
    var dark = base.mark === "dark", toward = dark ? "#FFFFFF" : "#000000";
    var a = accent.toLowerCase(), t = 0;
    while (contrast(a, base.pill) < 3 && t < 1) { t += 0.05; a = mix(accent, toward, t); }
    var o = {};
    for (var k in base) o[k] = base[k];
    o.focus = a;
    o.cur = mix(base.pill, a, dark ? 0.30 : 0.35);
    o.curedge = mix(base.pill, a, dark ? 0.62 : 0.80);
    o.hover = mix(base.pill, a, dark ? 0.50 : 0.60);
    return o;
}
