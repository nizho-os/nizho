// Dot clock: the desktop clock of the Dot style. Big hours and minutes in "Nizho Dot"
// (the round-dot Doto instance in /usr/share/fonts/nizho-doto) and a date line, on a
// card with a hairline border. Follows the locale's 12/24-hour choice. Shows nothing
// else: no weather or other lookups.
import QtQuick
import QtQuick.Layouts
import org.kde.plasma.plasmoid
import org.kde.plasma.core as PlasmaCore
import org.kde.kirigami as Kirigami

PlasmoidItem {
    id: root
    Plasmoid.backgroundHints: PlasmaCore.Types.NoBackground
    preferredRepresentation: fullRepresentation

    property date now: new Date()
    readonly property bool twelveHour: /a/i.test(Qt.locale().timeFormat(Locale.ShortFormat).replace(/'[^']*'/g, ""))

    Timer {
        interval: 1000
        running: true
        repeat: true
        triggeredOnStart: true
        onTriggered: root.now = new Date()
    }

    fullRepresentation: Rectangle {
        Layout.minimumWidth: Kirigami.Units.gridUnit * 14
        Layout.minimumHeight: Kirigami.Units.gridUnit * 7
        radius: 22
        color: Qt.alpha(Kirigami.Theme.backgroundColor, 0.93)
        border.width: 1
        border.color: Qt.alpha(Kirigami.Theme.textColor, 0.14)

        ColumnLayout {
            anchors.fill: parent
            anchors.margins: 22
            spacing: 10

            Text {
                Layout.fillWidth: true
                Layout.fillHeight: true
                text: Qt.formatTime(root.now, root.twelveHour ? "h:mm" : "HH:mm")
                font.family: "Nizho Dot"
                font.pixelSize: 200
                minimumPixelSize: 24
                fontSizeMode: Text.Fit
                verticalAlignment: Text.AlignVCenter
                color: Kirigami.Theme.textColor
            }
            RowLayout {
                Layout.fillWidth: true
                spacing: 8
                Rectangle {
                    Layout.preferredWidth: 7
                    Layout.preferredHeight: 7
                    radius: 3.5
                    color: Kirigami.ColorUtils.brightnessForColor(Kirigami.Theme.backgroundColor) === Kirigami.ColorUtils.Dark ? "#5B7CFF" : "#1F3FD1"
                }
                Text {
                    Layout.fillWidth: true
                    text: Qt.formatDate(root.now, "ddd d MMM").toUpperCase()
                          + (root.twelveHour ? "  " + Qt.formatTime(root.now, "AP") : "")
                    font.family: "monospace"
                    font.pixelSize: 11
                    font.letterSpacing: 0.6
                    color: Qt.alpha(Kirigami.Theme.textColor, 0.65)
                    elide: Text.ElideRight
                }
            }
        }
    }
}
