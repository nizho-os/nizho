.pragma library
// Window colours and whether each is a light look. Settings (nizho-settings, look_from) and the button in the quick
// settings (backend/Look.qml) are both tested with these, so that they cannot disagree.
var CASES = [
    { "colour": "246,247,249", "light": true },
    { "colour": "239,240,241", "light": true },
    { "colour": "214,214,208", "light": true },
    { "colour": "118,118,118", "light": true },
    { "colour": "117,117,117", "light": false },
    { "colour": "0,255,0", "light": true },
    { "colour": "255,0,0", "light": true },
    { "colour": "0,0,255", "light": false },
    { "colour": "32,35,38", "light": false },
    { "colour": "23,25,29", "light": false },
    { "colour": "0,0,0", "light": false }
]
