// Pixel helpers for the desktop widget tests. grabImage() returns DEVICE pixels, cropped to the grabbed item's
// logical size, so a test must (1) make the grabbed item dpr times larger than the thing it checks, and
// (2) turn a logical position into a device pixel by multiplying by Screen.devicePixelRatio and rounding.
// A .js file cannot read Screen, so the ratio is passed in: WidgetPx.px(img, x, y, Screen.devicePixelRatio).

// Size of a stage that is `logical` pixels wide on screen, large enough for grabImage to hold all of it.
function stage(logical, dpr) { return Math.ceil(logical * dpr) }

// The device pixel under a logical position, as {r, g, b, a} (0..255).
function px(img, x, y, dpr) { return dev(img, Math.round(x * dpr), Math.round(y * dpr)) }

// A device pixel by its own coordinates.
function dev(img, X, Y) { return { r: img.red(X, Y), g: img.green(X, Y), b: img.blue(X, Y), a: img.alpha(X, Y) } }

// True when the pixel is the colour c (a Qt color or a colour string) (one level of rounding allowed).
function same(p, c) {
    c = Qt.color(c)
    return Math.abs(p.r - c.r * 255) <= 1 && Math.abs(p.g - c.g * 255) <= 1 && Math.abs(p.b - c.b * 255) <= 1
}

function text(p) { return "rgba(" + p.r + "," + p.g + "," + p.b + "," + p.a + ")" }
