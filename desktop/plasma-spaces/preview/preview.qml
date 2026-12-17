// Standalone preview with fake data (writes a PNG; pass the path after --):
//   QT_QPA_PLATFORM=offscreen qml preview.qml -- /path/preview.png
// Draws the ridge alone, then the bar with its open list, in light and in dark colours.
import QtQuick
import QtQuick.Window
import "../contents/ui"

Window {
    id: win
    visible: true
    width: 760
    height: 760
    color: "#c9d3d0"

    property string out: Qt.application.arguments.length > 1 ? Qt.application.arguments[Qt.application.arguments.length - 1] : "preview.png"

    readonly property var spaces: [
        { id: "w", name: "Work", icon: "briefcase" },
        { id: "s", name: "Study", icon: "graduation" },
        { id: "p", name: "Personal", icon: "house" }
    ]

    // Stand-in for Kirigami.Icon: a small outlined square, so layout is visible.
    Component {
        id: fakeIcon
        Rectangle {
            property string iconName: ""
            property int iconSize: 16
            property color iconColor: "black"
            implicitWidth: iconSize
            implicitHeight: iconSize
            color: "transparent"
            border.width: 1
            border.color: iconColor
            radius: iconName.indexOf("check") >= 0 ? iconSize / 2 : 3
        }
    }

    Rectangle { anchors.fill: parent; color: "#c9d3d0" }

    component Panel: Item {
        id: panel
        property bool dark: false
        width: 372
        height: 330
        readonly property color text: dark ? "#ecEff3" : "#1f2328"
        readonly property color barBg: dark ? "#23262d" : "#f3f5f4"
        readonly property color popBg: dark ? "#2b2f37" : "#ffffff"
        readonly property color accent: dark ? "#4db491" : "#1f7a5c"
        Rectangle {
            width: parent.width; height: 36; color: panel.barBg
            SpacesBar {
                x: 12
                anchors.verticalCenter: parent.verticalCenter
                height: 28
                mode: "spaces"
                spaces: win.spaces
                currentId: "w"
                iconComponent: fakeIcon
                lineColor: Qt.alpha(panel.text, 0.7)
                markColor: panel.accent
                textColor: panel.text
                textFont.family: "Inter"
                textFont.pixelSize: 13
            }
        }
        Rectangle {
            x: 12; y: 44
            width: list.width; height: list.height
            radius: 12
            color: panel.popBg
            border.width: 1
            border.color: Qt.alpha(panel.text, 0.12)
            SpaceList {
                id: list
                spaces: win.spaces
                currentId: "w"
                iconComponent: fakeIcon
                textColor: panel.text
                dimColor: Qt.alpha(panel.text, 0.6)
                accentColor: panel.accent
                hoverColor: Qt.alpha(panel.text, 0.08)
                separatorColor: Qt.alpha(panel.text, 0.08)
                textFont.family: "Inter"
                textFont.pixelSize: 13
                Component.onCompleted: focusCurrent()
            }
        }
    }

    Column {
        anchors.centerIn: parent
        spacing: 16
        Row {
            spacing: 16
            Panel { dark: false }
            Panel { dark: true }
        }
        Row {
            spacing: 24
            Repeater {
                model: [{n: 1, c: 0}, {n: 4, c: 2}]
                Rectangle {
                    width: 160; height: 34; color: "#23262d"
                    Ridge {
                        x: 12; anchors.verticalCenter: parent.verticalCenter; height: 22
                        count: modelData.n; current: modelData.c
                        lineColor: "#b4b9c2"
                    }
                }
            }
        }
    }
    Timer {
        interval: 600; running: true
        onTriggered: win.contentItem.grabToImage(function (r) { r.saveToFile(win.out); Qt.quit() })
    }
}
