import QtQuick

// The left of Home while no song is shown: the time, the date and this week with today marked. While titles are
// hidden the song's line takes the week's place, and `week` is false.
Item {
    id: face
    property var shell
    property real room: 400        // how wide it may be, from x 24
    property bool week: true
    readonly property var look: shell.look
    function s(v) { return Math.round(v * shell.dpr) / shell.dpr }
    property Clock clock: Clock {}
    width: s(24 + room); height: s(264)

    BigTime { x: face.s(24); shell: face.shell; clock: face.clock; room: face.room }
    Text {
        x: face.s(30); y: face.s(176 - baselineOffset); width: face.s(face.room - 6)
        textFormat: Text.PlainText
        elide: Text.ElideRight
        fontSizeMode: Text.HorizontalFit; minimumPixelSize: 15     // a long one on a narrow screen
        text: face.clock.longDay
        color: face.look.ink
        font.family: face.look.serif
        font.pixelSize: 24
    }
    readonly property real step: Math.min(54, Math.floor((room - 32) / 6))
    Repeater {
        model: face.week ? face.clock.week : []
        Item {
            id: day
            required property int index
            required property var modelData
            readonly property bool today: modelData.today
            x: face.s(26 + index * face.step); y: face.s(208); width: face.s(32); height: face.s(52)
            Accessible.role: Accessible.StaticText
            Accessible.name: modelData.spoken + (today ? ", today" : "")
            Text {
                x: face.s((parent.width - width) / 2); y: face.s((16 - height) / 2)
                textFormat: Text.PlainText
                text: day.modelData.name
                color: face.look.ink2
                font.pixelSize: 12
                Accessible.ignored: true
            }
            Rect { shell: face.shell; visible: day.today; y: face.s(20); width: face.s(32); height: width; radius: width / 2; color: face.look.ink }
            Text {
                x: face.s((parent.width - width) / 2); y: face.s(36 - height / 2)
                textFormat: Text.PlainText
                text: day.modelData.number
                color: day.today ? face.look.face : face.look.ink
                font.pixelSize: 14
                font.weight: day.today ? Font.DemiBold : Font.Normal
                font.features: { "tnum": 1 }
                Accessible.ignored: true
            }
        }
    }
}
