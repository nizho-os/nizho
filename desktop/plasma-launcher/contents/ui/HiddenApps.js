// Programs the launcher keeps out of its list of all apps. Each one starts as before, from a terminal or by the program
// that needs it; nothing is removed or changed on the computer. scripts/test-launcher-lists.py checks this file.
//
// SPDX-License-Identifier: GPL-3.0-or-later
.pragma library

// A second "Settings" beside Nizho's: not in the list and not in the search. Nizho's own buttons still open its pages.
const NOWHERE = {
    "kdesystemsettings": "KDE System Settings",
    "systemsettings": "System Settings"
}

// "applications:org.kde.ktnef.desktop", "org.kde.ktnef.desktop" and "file:///usr/share/applications/org.kde.ktnef.desktop"
// all name the same program.
function plainId(id) {
    return String(id || "").replace(/^applications:/, "").replace(/^.*\//, "").replace(/\.desktop(\?.*)?$/, "")
}

function has(names, app) {
    return Object.prototype.hasOwnProperty.call(names, app)
}

function inList(id) {
    const app = plainId(id)
    return !has(NOWHERE, app)
}

function inSearch(id) {
    return !has(NOWHERE, plainId(id))
}
