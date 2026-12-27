import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import org.kde.plasma.workspace.timezoneselector
import "zones.js" as Zones

ColumnLayout {
    id: page

    property string cfg_zoneFirst
    property string cfg_zoneFirstDefault
    property string cfg_zoneSecond
    property string cfg_zoneSecondDefault

    // Which of the two cities the list below sets.
    property int editing: 0
    readonly property string current: editing === 0 ? cfg_zoneFirst : cfg_zoneSecond

    // The system's own list (tzdata); nothing is looked up online.
    readonly property var allIds: {
        var raw = TimeZoneUtils.availableTimeZoneIds()
        var out = []
        for (var i = 0; i < raw.length; ++i)
            out.push(String(raw[i]))
        return out
    }
    readonly property var shown: Zones.filter(allIds, search.text)

    function pick(id) {
        if (editing === 0)
            cfg_zoneFirst = id
        else
            cfg_zoneSecond = id
    }
    function nameOf(id) { return id === "" ? i18n("This computer's time zone") : Zones.city(id) }

    spacing: Kirigami.Units.smallSpacing

    RowLayout {
        Layout.fillWidth: true
        QQC2.RadioButton {
            checked: page.editing === 0
            text: i18n("First city: %1", page.nameOf(page.cfg_zoneFirst))
            onClicked: page.editing = 0
        }
        QQC2.RadioButton {
            checked: page.editing === 1
            text: i18n("Second city: %1", page.nameOf(page.cfg_zoneSecond))
            onClicked: page.editing = 1
        }
    }

    Kirigami.SearchField {
        id: search
        Layout.fillWidth: true
        placeholderText: i18n("Search for a city")
    }

    QQC2.ScrollView {
        Layout.fillWidth: true
        Layout.preferredHeight: Kirigami.Units.gridUnit * 14
        Layout.minimumHeight: Kirigami.Units.gridUnit * 6
        Layout.fillHeight: true

        ListView {
            id: list
            clip: true
            model: page.shown
            currentIndex: -1
            delegate: QQC2.ItemDelegate {
                id: row
                required property string modelData
                width: ListView.view.width
                highlighted: modelData === page.current
                onClicked: page.pick(modelData)
                contentItem: Kirigami.TitleSubtitle {
                    title: Zones.city(row.modelData)
                    subtitle: row.modelData
                    selected: row.highlighted
                }
            }
        }
    }

    QQC2.Button {
        text: i18n("Use this computer's time zone")
        enabled: page.current !== ""
        onClicked: page.pick("")
    }
}
