// The launcher's own colours and the two rules of its layout, as in the approved pictures
// (design-sources/ribbon-icons/nizho-launcher-v2-day.png and -night.png). Plasma's popups are Breeze grey
// (#eff0f1, #202326); the launcher is a shade lighter by day and a shade darker by night, with a white
// field for typing. Text colours stay those of the Plasma style.
//
// SPDX-License-Identifier: GPL-3.0-or-later
.pragma library

const LIGHT = { panel: "#f6f7f9", field: "#ffffff", edge: "#c9ced3", rule: "#dde1e5", plate: "#ffffff", hover: "#e7ecea", quiet: "#5c5c5c" }
const DARK = { panel: "#1e2225", field: "#262b2e", edge: "#3a4145", rule: "#33393c", plate: "#30373a", hover: "#2a3336", quiet: "#a6abad" }

function colours(dark) {
    return dark ? DARK : LIGHT
}

// The name under a pinned icon. The office apps are pinned side by side, so "Writer" and "Calc" say enough
// there; the A to Z list and the search keep the whole name.
function tileName(name) {
    const text = String(name || "")
    const short = text.replace(/^LibreOffice\s+(?=[^\s0-9])/, "")
    return short
}

// Pinned apps stay in place and only the list under them scrolls, as long as the list keeps `rows` rows
// of its own. On a small screen with large text or many pins it does not: then everything scrolls together,
// so that every app can still be reached.
function pinnedStays(room, rowHeight, rows) {
    return rowHeight > 0 && room >= rowHeight * (rows || 3)
}
