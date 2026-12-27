import QtQuick
import QtQuick.Controls as QQC2
import org.kde.kirigami as Kirigami

Kirigami.FormLayout {
    property alias cfg_large: large.checked
    property bool cfg_largeDefault
    QQC2.Switch { id: large; Kirigami.FormData.label: i18n("Size:"); text: i18n("Large (2 x 2)") }
}
