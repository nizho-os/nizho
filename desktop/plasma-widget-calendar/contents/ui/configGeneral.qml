import QtQuick
import QtQuick.Controls as QQC2
import org.kde.kirigami as Kirigami

Kirigami.FormLayout {
    id: page

    property string cfg_size
    property string cfg_sizeDefault

    QQC2.ComboBox {
        id: sizeBox
        Kirigami.FormData.label: i18n("Size:")
        textRole: "text"
        valueRole: "value"
        model: [{ value: "S", text: i18n("Small") }, { value: "M", text: i18n("Medium") }, { value: "L", text: i18n("Large") }]
        currentIndex: Math.max(0, indexOfValue(page.cfg_size))
        onActivated: page.cfg_size = currentValue
    }
}
