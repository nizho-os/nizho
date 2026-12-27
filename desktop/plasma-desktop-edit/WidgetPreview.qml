// One widget as the "Add widgets" panel shows it.
import QtQuick
import org.nizho.ribbon
import org.nizho.widgets as Widgets
import "Catalog.js" as Catalog

Item {
    id: preview

    property var entry: null
    property string size: "S"
    property bool dark: false
    property var tr: function (s) { return s }

    implicitWidth: size === "S" ? 160 : 336
    implicitHeight: size === "L" ? 336 : 160

    Widgets.ClockData { id: clock }

    readonly property var parts: ({ ClockView: clockView, AnalogView: analogView, CalendarView: calendarView, WorldView: worldView,
                                    BatteryView: batteryView, PowerView: powerView, TogglesView: togglesView, TimerView: timerView,
                                    MediaView: mediaView, PrivacyView: privacyView })
    Component { id: clockView; ClockView {} }
    Component { id: analogView; AnalogView {} }
    Component { id: calendarView; CalendarView {} }
    Component { id: worldView; WorldView {} }
    Component { id: batteryView; BatteryView {} }
    Component { id: powerView; PowerView {} }
    Component { id: togglesView; TogglesView {} }
    Component { id: timerView; TimerView {} }
    Component { id: mediaView; MediaView {} }
    Component { id: privacyView; PrivacyView {} }

    function fill() {
        if (!entry || !view.item)
            return
        var p = Catalog.props(entry.view, clock.now, clock.timeText, clock.twelveHour, Qt.locale(), tr)
        for (var k in p)
            view.item[k] = p[k]
        if (view.item.tr !== undefined)
            view.item.tr = tr
        view.item.size = Qt.binding(function () { return preview.size })
        view.item.dark = Qt.binding(function () { return preview.dark })
    }

    Loader {
        id: view
        anchors.fill: parent
        sourceComponent: preview.entry ? preview.parts[preview.entry.view] : null
        onLoaded: preview.fill()
    }
    Connections { target: clock; function onTimeTextChanged() { preview.fill() } }
}
