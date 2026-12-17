.pragma library

// The logic behind the Spaces widget, kept free of Plasma imports so it can be tested.

var FALLBACK_ICON = "nizho-space-other-symbolic"

var KEY_UP = 0x01000013
var KEY_DOWN = 0x01000015
var KEY_HOME = 0x01000010
var KEY_END = 0x01000011

// What the widget shows: the spaces, the desktops, or nothing.
// A count of 0 (the activity manager is not answering) counts as 1.
function mode(spaceCount, desktopCount) {
    if (Math.max(spaceCount, 1) > 1) return "spaces"
    if (Math.max(desktopCount, 1) > 1) return "desktops"
    return "hidden"
}

// ids in order -> [{id, name, icon}]. An empty name stays empty: the view shows its own fallback.
function spacesFrom(ids, nameOf, iconOf) {
    var out = []
    for (var i = 0; i < ids.length; i++) {
        var id = ids[i]
        var name = String(nameOf(id) || "").trim()
        var icon = iconOf(id) || ""
        out.push({ id: id, name: name, icon: icon !== "" ? icon : FALLBACK_ICON })
    }
    return out
}

function indexOfId(spaces, id) {
    for (var i = 0; i < spaces.length; i++) {
        if (spaces[i].id === id) return i
    }
    return -1
}

// Up/Down move one row, Home/End jump to the ends; no wrap-around.
function moveFocus(index, count, key) {
    if (count <= 0) return -1
    var next = index
    if (key === KEY_UP) next = index - 1
    else if (key === KEY_DOWN) next = index + 1
    else if (key === KEY_HOME) next = 0
    else if (key === KEY_END) next = count - 1
    return Math.max(0, Math.min(count - 1, next))
}
