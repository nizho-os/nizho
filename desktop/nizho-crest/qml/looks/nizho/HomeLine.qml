import QtQuick

// A small line of Home: a sign and a word or number beside it. One that does something is a button.
Item {
    id: line
    property var shell
    property string path
    property alias text: words.text
    property color ink: shell.look.ink
    property string label                 // what a screen reader says
    property bool acts: false
    signal activated()
    function s(v) { return Math.round(v * shell.dpr) / shell.dpr }
    height: s(20)
    Accessible.role: Accessible.StaticText
    Accessible.name: label
    Accessible.ignored: acts
    Button {
        visible: line.acts
        shell: line.shell
        x: line.s(-4); y: line.s(-1); width: line.s(line.width + 4); height: line.s(22)
        radius: 6
        fill: line.shell.look.face
        label: line.label
        onActivated: line.activated()
    }
    // "100 %" and "24:59" may stand a little past the edge, where the panel keeps 24 px free. What is longer still, a
    // timer of hours, goes without the sign: the ring beside it says what it is.
    readonly property bool signed: 24 + Math.ceil(words.implicitWidth) <= width + 10
    Icon { shell: line.shell; visible: line.signed; size: 20; path: line.path; color: line.ink }
    Text {
        id: words
        x: line.s(line.signed ? 24 : 0); y: line.s(10 - height / 2)
        textFormat: Text.PlainText
        color: line.ink
        font.pixelSize: 13
        font.weight: Font.Medium
        font.features: { "tnum": 1 }
        Accessible.ignored: true
    }
}
