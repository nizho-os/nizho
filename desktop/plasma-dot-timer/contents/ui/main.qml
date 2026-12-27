// Dot focus timer: a 2 x 1 tile with the time as a dot-matrix number and dot arrows to set it. Idle: the length in
// minutes (1 to 99), set with the arrows, the scroll wheel or Up and Down, one minute a step. Space, Enter or a click
// starts it. Running: the tile is the mark colour with the number counting down and "ENDS hh:mm"; Space or a click
// pauses, and again resumes. Paused: Escape or the right-click menu resets it. Done: "DONE AT hh:mm" and a notification;
// a click goes back to idle. The end is kept as an absolute time, so sleep or a restart of the desktop cannot change it.
import QtQuick
import org.kde.plasma.plasmoid
import org.kde.plasma.core as PlasmaCore
import org.kde.notification
import org.nizho.dot
import org.nizho.widgets as Widgets
import "text.js" as Rules

PlasmoidItem {
    id: root
    Plasmoid.backgroundHints: PlasmaCore.Types.NoBackground
    preferredRepresentation: fullRepresentation

    readonly property bool twelveHour: /a/i.test(Qt.locale().timeFormat(Locale.ShortFormat).replace(/'[^']*'/g, ""))

    Widgets.WidgetScene { id: scene }
    TimerModel {
        id: timer
        shown: scene.shown
        onShownChanged: tick()
        onChanged: root.save()
        onFinished: done.sendEvent()
    }
    Notification {
        id: done
        componentName: "plasma_workspace"
        eventId: "notification"
        iconName: "chronometer"
        title: i18n("Focus timer")
        text: Rules.notificationText(timer.current, root.twelveHour, i18n)
    }

    function save() {
        var s = timer.current
        Plasmoid.configuration.mode = s.mode
        Plasmoid.configuration.lengthMin = s.lengthMin
        Plasmoid.configuration.endEpoch = s.endEpoch
        Plasmoid.configuration.remainingMs = s.remainingMs
        Plasmoid.configuration.notified = s.notified
        Plasmoid.configuration.late = s.late
    }
    Component.onCompleted: timer.load({ mode: Plasmoid.configuration.mode, lengthMin: Plasmoid.configuration.lengthMin,
                                        endEpoch: Plasmoid.configuration.endEpoch, remainingMs: Plasmoid.configuration.remainingMs,
                                        notified: Plasmoid.configuration.notified, late: Plasmoid.configuration.late })

    Plasmoid.contextualActions: [
        PlasmaCore.Action {
            text: i18n("Reset")
            icon.name: "edit-reset"
            enabled: Rules.canReset(timer.current)
            onTriggered: timer.reset()
        }
    ]

    fullRepresentation: DotFrame {
        cols: 2
        rows: 1

        TimerTile {
            anchors.fill: parent
            clock: timer
            twelveHour: root.twelveHour
            tr: i18n
            trp: i18np
        }
    }
}
