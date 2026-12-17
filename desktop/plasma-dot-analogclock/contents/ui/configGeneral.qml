import QtQuick
import QtQuick.Controls as QQC2
import org.kde.kirigami as Kirigami

Kirigami.FormLayout {
    property alias cfg_showSeconds: seconds.checked
    property bool cfg_showSecondsDefault
    QQC2.Switch { id: seconds; Kirigami.FormData.label: i18n("Seconds:"); text: i18n("Show the seconds hand") }
}
