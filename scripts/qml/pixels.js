// Reads a line in a picture from grabImage(): how thick it is in pixels of the screen, not in the item's own numbers.
// How many pixels in a row have the colour, for each stretch along column `at` (or, across, along row `at`).
function runs(img, at, length, colour, across) {
    var out = [], n = 0
    for (var i = 0; i < length; i++) {
        var hit = across ? Qt.colorEqual(img.pixel(i, at), colour) : Qt.colorEqual(img.pixel(at, i), colour)
        if (hit) n++
        else if (n > 0) { out.push(n); n = 0 }
    }
    if (n > 0) out.push(n)
    return out
}

function filled(n, value) { var a = []; for (var i = 0; i < n; i++) a.push(value); return a }
