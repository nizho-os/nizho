import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import org.kde.plasma.workspace.timezoneselector
import "zones.js" as Zones

ColumnLayout {
    id: page

    property string cfg_timeZone
    property string cfg_timeZoneDefault
    property alias cfg_label: labelField.text
    property string cfg_labelDefault

    // The system's own list (tzdata); nothing is looked up online.
    readonly property var allIds: {
        var raw = TimeZoneUtils.availableTimeZoneIds()
        var out = []
        for (var i = 0; i < raw.length; ++i)
            out.push(String(raw[i]))
        return out
    }
    readonly property var shown: Zones.filter(allIds, search.text)

    spacing: Kirigami.Units.smallSpacing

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
                highlighted: modelData === page.cfg_timeZone
                onClicked: page.cfg_timeZone = modelData
                contentItem: Kirigami.TitleSubtitle {
                    title: Zones.city(row.modelData)
                    subtitle: row.modelData
                    selected: row.highlighted
                }
            }
        }
    }

    RowLayout {
        Layout.fillWidth: true
        QQC2.Label { text: i18n("Name to show:") }
        QQC2.TextField {
            id: labelField
            Layout.fillWidth: true
            maximumLength: 30
            placeholderText: page.cfg_timeZone !== "" ? Zones.city(page.cfg_timeZone) : ""
        }
    }
}
