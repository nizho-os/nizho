.pragma library

// The time as the Dot clock shows it. Qt's "h" is a 24-hour hour unless the same format has AM/PM, so the
// 12-hour hour is worked out here: 0 and 12 are 12, 13 is 1.
function timeText(d, twelveHour) {
    var mm = (d.getMinutes() < 10 ? "0" : "") + d.getMinutes()
    if (twelveHour)
        return (d.getHours() % 12 === 0 ? 12 : d.getHours() % 12) + ":" + mm
    return (d.getHours() < 10 ? "0" : "") + d.getHours() + ":" + mm
}

// The caption's city, named the way the Dot world clock names a zone ("Asia/Kolkata" -> "Kolkata"; the Etc zones
// use the POSIX sign, which is reversed: "Etc/GMT+5" is five hours behind UTC and is named "GMT\u22125").
function city(id) {
    var etc = /^Etc\/GMT([+\-])(\d{1,2})$/.exec(String(id))
    if (etc)
        return "GMT" + (etc[1] === "+" ? "\u2212" : "+") + Number(etc[2])
    var parts = String(id).split("/")
    return parts[parts.length - 1].replace(/_/g, " ")
}
