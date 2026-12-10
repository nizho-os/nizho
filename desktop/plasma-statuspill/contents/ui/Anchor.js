.pragma library

// Where this bar's dot row is, in the form nizho-privacy-dots' SetAnchor wants it:
// [screen, xFromRight, yCentre, barBottom, animate]. All numbers are whole pixels in 0..16384, and the
// screen name is a connector such as eDP-1 ([A-Za-z0-9._-], 1 to 64 characters); anything else gives null.

var MAX = 16384

function ok(n) { return typeof n === "number" && isFinite(n) && n >= 0 && n <= MAX }

// pillRightX and pillCentreY are the dot row's right edge and vertical centre in window coordinates;
// winW and winH are the bar window's size (the bar spans the screen, so its height is the bar's bottom).
function args(screenName, pillRightX, pillCentreY, winW, winH, animate) {
    if (typeof screenName !== "string" || !/^[A-Za-z0-9._-]{1,64}$/.test(screenName)) return null
    var xFromRight = Math.round(winW - pillRightX)
    var yCentre = Math.round(pillCentreY)
    var barBottom = Math.round(winH)
    if (!ok(xFromRight) || !ok(yCentre) || !ok(barBottom)) return null
    return [screenName, xFromRight, yCentre, barBottom, !!animate]
}

// Same arguments, same key: lets the caller skip a call that would repeat the last one.
function key(a) { return a ? a.join("|") : "" }
