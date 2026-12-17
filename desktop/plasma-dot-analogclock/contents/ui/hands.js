.pragma library
// Hand angles in degrees clockwise from 12 o'clock. The hour hand moves with the minutes; the minute hand
// moves with the seconds. Pure so it can be tested without Plasma.

function angles(h, m, s) {
    return { hour: (h % 12 + m / 60) * 30, minute: (m + s / 60) * 6, second: s * 6 }
}
