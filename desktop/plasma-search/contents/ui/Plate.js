// The plate behind a control of the top bar, from the bar's text colour: a dark one with a light edge on a dark bar,
// a light grey one with a darker edge on a light bar. The search button and the privacy pill carry the same file.
.pragma library

function lightBar(ink) { return 0.2126 * ink.r + 0.7152 * ink.g + 0.0722 * ink.b < 0.5 }

// busy: under the pointer, with the keyboard focus, or open. rest and pressed: how solid the dark bar's plate is.
function fill(ink, busy, rest, pressed) {
    if (lightBar(ink)) { return Qt.rgba(ink.r, ink.g, ink.b, busy ? 0.14 : 0.06) }
    return busy ? Qt.rgba(1, 1, 1, pressed) : Qt.rgba(0.05, 0.07, 0.12, rest)
}

function edge(ink) { return lightBar(ink) ? Qt.rgba(ink.r, ink.g, ink.b, 0.22) : Qt.rgba(1, 1, 1, 0.18) }
