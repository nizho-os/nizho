// Which search results the launcher shows. Plasma's apps runner also matches spelling slips and
// keywords the user never sees, so "konsole" listed other consoles and "youtube" a settings page
// with no YouTube in its name (reported on a Victus, 21 Dec). A result stays only when every typed
// word starts a word of its name or of the line under it ("term" finds Konsole, "Terminal").
// A few everyday words that Plasma knows only as keywords are looked up in KNOWN.
.pragma library

// Words: runs of digits, Latin letters and any non-ASCII letters (Tamil, Hindi, ...), after accents are dropped; dashes and quotes split words.

function words(text) {
    return String(text || "").normalize("NFD").replace(/[\u0300-\u036f]/g, "").toLowerCase()
        .split(/[^0-9a-z\u00aa-\u1fff\u2070-\uffff]+/).filter(w => w.length > 0)
}

// What people type for things whose name says it differently, and the words to look for instead:
// "resolution" is Display Configuration, "vscode" is Visual Studio Code, and
// "file manager" is Files, whose second line is its own name, Dolphin.
const KNOWN = {
    "archiving tool": ["ark"],
    "brightness": ["display", "power"],
    "capture": ["spectacle"],
    "contact manager": ["kaddressbook"],
    "dark mode": ["nizho settings"],
    "dark theme": ["nizho settings"],
    "document viewer": ["okular"],
    "email": ["mail"],
    "file manager": ["dolphin"],
    "flathub": ["app library"],
    "gimp": ["image manipulation"],
    "image viewer": ["gwenview"],
    "light mode": ["nizho settings"],
    "light theme": ["nizho settings"],
    "mail client": ["kmail"],
    "music player": ["elisa"],
    "organizer": ["korganizer"],
    "pair": ["bluetooth"],
    "password": ["wallet", "user accounts"],
    "remove": ["app library", "discover"],
    "resolution": ["display"],
    "scientific calculator": ["kcalc"],
    "uninstall": ["app library", "discover"],
    "video player": ["dragon player"],
    "volume": ["sound", "audio"],
    "vpn": ["networking"],
    "vscode": ["visual studio code"]
}

// The typed text is one of those words, or at least four letters of one.
function known(want, have) {
    const typed = want.join(" ")
    return Object.keys(KNOWN).some(k => (k === typed || (typed.length >= 4 && k.startsWith(typed)))
        && KNOWN[k].some(t => words(t).every(w => have.some(h => h.startsWith(w)))))
}

// "wifi" and "Wi-Fi", "email" and "E-Mail": the typed text starts some run of words written together.
function together(want, have) {
    const typed = want.join("")
    return typed.length >= 3 && have.some((w, i) => have.slice(i).join("").startsWith(typed))
}

function shown(typed, name, description) {
    const want = words(typed)
    if (want.length === 0) {
        return true
    }
    // One or two letters ("y") would start some word of almost every description, so they match names only.
    const short = want.length === 1 && want[0].length < 3
    const have = short ? words(name) : words(name).concat(words(description))
    return want.every(w => have.some(h => h.startsWith(w))) || together(want, words(name))
        || known(want, words(name).concat(words(description)))
}

// The letter an app is listed under: accents dropped, digits and signs together under "#". The first character is taken
// whole: an emoji is two units, and half of it is drawn as a box with a question mark; a Korean syllable is put together again.
function letter(name) {
    const w = words(name)
    const first = w.length > 0 ? String.fromCodePoint(w[0].normalize("NFC").codePointAt(0)).toUpperCase() : "#"
    const at = first.codePointAt(0)
    const sign = at >= 0x2070 && at < 0x2c00 || at >= 0xe000 && at < 0xf900 || at >= 0x1f000 && at < 0x20000
    return sign || /[0-9]/.test(first) ? "#" : first
}
