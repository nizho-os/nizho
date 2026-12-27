import QtQuick

// The time now, one step a minute, and how this language writes it. Exists only while something shows it.
Item {
    id: clock
    property date now: new Date()
    property var lang: Qt.locale()      // (the tests put in others)
    readonly property bool monthFirst: /M+.*d/.test(lang.dateFormat(Locale.ShortFormat))
    readonly property string time: now.toLocaleTimeString(lang, Locale.ShortFormat)
    readonly property string day: now.toLocaleDateString(lang, monthFirst ? "ddd MMM d" : "ddd d MMM")
    readonly property string longDay: now.toLocaleDateString(lang, monthFirst ? "dddd MMMM d" : "dddd d MMMM")
    // "am" and "pm" apart from the figures, on the side the language puts them
    readonly property var parts: /^(\D*?)\s*(\d.*\d)\s*(\D*)$/.exec(time) || ["", "", time, ""]
    readonly property string figures: parts[2]
    readonly property string half: (parts[1] + parts[3]).trim()
    // this week, from the day it starts on where the person is
    readonly property var week: {
        var out = [], first = lang.firstDayOfWeek % 7, back = (now.getDay() - first + 7) % 7
        for (var i = 0; i < 7; i++) {
            var d = new Date(now.getFullYear(), now.getMonth(), now.getDate() - back + i, 12)
            out.push({ name: lang.standaloneDayName(d.getDay(), Locale.ShortFormat), number: d.toLocaleDateString(lang, "d"), today: i === back, spoken: d.toLocaleDateString(lang, "dddd d MMMM") })
        }
        return out
    }
    visible: false
    Timer {
        interval: 60000 - (Date.now() % 60000) + 20
        running: true; repeat: true
        onTriggered: { clock.now = new Date(); interval = 60000 - (Date.now() % 60000) + 20 }
    }
}
