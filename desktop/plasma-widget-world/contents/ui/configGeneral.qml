import QtQuick
import QtQuick.Controls as QQC2
import org.kde.kirigami as Kirigami
import QtQuick.Layouts
import org.nizho.widgets as Widgets

Kirigami.FormLayout {
    id: page

    property string cfg_size
    property string cfg_sizeDefault

    QQC2.ComboBox {
        id: sizeBox
        Kirigami.FormData.label: i18n("Size:")
        textRole: "text"
        valueRole: "value"
        model: [{ value: "S", text: i18n("Small") }, { value: "M", text: i18n("Medium") }]
        currentIndex: Math.max(0, indexOfValue(page.cfg_size))
        onActivated: page.cfg_size = currentValue
    }

    property var cfg_timeZones: []
    property var cfg_timeZonesDefault: []

    Widgets.Zones { id: zones }
    readonly property var chosen: {
        var out = []
        for (var i = 0; i < cfg_timeZones.length; ++i)
            if (String(cfg_timeZones[i]) !== "")
                out.push(String(cfg_timeZones[i]))
        return out
    }

    function toggle(id) {
        var list = chosen.slice()
        var at = list.indexOf(id)
        if (at >= 0)
            list.splice(at, 1)
        else if (list.length < 3)
            list.push(id)
        cfg_timeZones = list
    }

    QQC2.Label {
        Kirigami.FormData.label: i18n("Cities:")
        text: page.chosen.length ? page.chosen.map(function (id) { return Widgets.ZoneMath.city(id) }).join(", ")
                                 : i18n("None chosen")
    }
    QQC2.Label { text: i18n("Up to 3. The small widget shows the first.") }

    Kirigami.SearchField {
        id: search
        Layout.fillWidth: true
        placeholderText: i18n("Search for a city")
    }
    QQC2.ScrollView {
        Layout.fillWidth: true
        Layout.preferredHeight: Kirigami.Units.gridUnit * 14

        ListView {
            clip: true
            model: Widgets.ZoneMath.filter(zones.ids, search.text)
            currentIndex: -1
            delegate: QQC2.CheckDelegate {
                required property string modelData
                width: ListView.view.width
                text: Widgets.ZoneMath.city(modelData) + " (" + modelData + ")"
                checked: page.chosen.indexOf(modelData) >= 0
                enabled: checked || page.chosen.length < 3
                onClicked: page.toggle(modelData)
            }
        }
    }
}
