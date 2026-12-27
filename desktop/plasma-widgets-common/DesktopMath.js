.pragma library
// What the windows on the current desktop mean for the widgets behind them. Pure functions, testable without
// Plasma. A window: { active, whole, x, y }: whole = maximised or full screen, x and y = its screen's corner.

// Screens with a window over all of the desktop, each once.
function covered(windows) {
    var out = []
    windows.forEach(function (w) {
        if (w.whole && !out.some(function (c) { return c.x === w.x && c.y === w.y }))
            out.push({ x: w.x, y: w.y })
    })
    return out
}

// Whether an app is in front. before: the answer until now, kept while the focus is somewhere that says nothing
// (a menu of the shell).
function inFront(before, windows, desktopFocused) {
    if (windows.some(function (w) { return w.active }))
        return true
    if (windows.length === 0 || desktopFocused)
        return false
    return before
}
