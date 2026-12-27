import QtQuick
import QtQuick.Controls as QQC2
import org.kde.kirigami as Kirigami

Kirigami.FormLayout {
    property alias cfg_showName: showName.checked
    property bool cfg_showNameDefault
    QQC2.CheckBox { id: showName; Kirigami.FormData.label: i18n("Network name:"); text: i18n("Show the network name") }
    QQC2.Label { text: i18n("Not while the screen is shared, or when Nizho can't tell."); textFormat: Text.PlainText; wrapMode: Text.WordWrap; font: Kirigami.Theme.smallFont }
}
