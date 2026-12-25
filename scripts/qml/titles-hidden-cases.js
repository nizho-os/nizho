.pragma library

// Whether music titles may be shown, for what the privacy dots report. One table for the two places that decide it:
// Crest (desktop/nizho-crest/tests/tst_media.cpp) and the quick settings (tst_menu_backend.qml).
// there: the dots' name is on the bus; state and captures: their properties, "" = no answer yet; why: "" = shown.
var CASES = [
    { there: true, state: "ok", captures: '[]', why: "" },
    { there: true, state: "ok", captures: '[{"kind":"microphone","name":"x"},{"kind":"camera","name":"y"}]', why: "" },
    { there: true, state: "ok", captures: '[{"kind":"screen","name":"OBS","source":"portal"}]', why: "shared" },
    { there: true, state: "ok", captures: '[{"kind":"microphone"},{"kind":"screen"}]', why: "shared" },
    { there: true, state: "ok", captures: '', why: "shared" },
    { there: true, state: "ok", captures: 'not json', why: "shared" },
    { there: true, state: "ok", captures: '{}', why: "shared" },
    { there: true, state: "ok", captures: 'null', why: "shared" },
    { there: true, state: "ok", captures: '[1]', why: "shared" },
    { there: true, state: "ok", captures: '[null]', why: "shared" },
    { there: true, state: "ok", captures: '[[]]', why: "shared" },
    { there: true, state: "ok", captures: '[{"kind":"screen"', why: "shared" },
    { there: true, state: "unknown", captures: '[]', why: "unread" },
    { there: true, state: "unknown", captures: '[{"kind":"screen"}]', why: "unread" },
    { there: true, state: "", captures: '', why: "unread" },
    { there: false, state: "ok", captures: '[]', why: "off" },
    { there: false, state: "ok", captures: '[{"kind":"screen"}]', why: "off" },
    { there: false, state: "", captures: '', why: "off" }
]
