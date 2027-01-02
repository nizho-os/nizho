// A click on a large part of a widget (or on all of it), in place of a MouseArea, that leaves the press to Plasma's widget
// container as well. So the widget can also be dragged from here: a MouseArea, and a TapHandler too, keep the press for
// themselves, and then the container never has the pointer. A press that moves, or that lasts as long as Plasma's press
// and hold, is no click.
import QtQuick

Item {
    id: area

    property int cursorShape: Qt.PointingHandCursor
    readonly property alias containsMouse: over.hovered
    readonly property bool pressed: press.active && press.still
    signal clicked()

    HoverHandler { id: over; cursorShape: area.cursorShape }
    PointHandler {
        id: press
        property double since: 0
        property bool still: false
        target: null
        acceptedButtons: Qt.LeftButton
        onPointChanged: {
            if (!active)
                return
            var d = Qt.point(point.scenePosition.x - point.scenePressPosition.x, point.scenePosition.y - point.scenePressPosition.y)
            if (Math.abs(d.x) + Math.abs(d.y) >= Application.styleHints.startDragDistance)
                still = false
        }
        // Let go, not taken away: by a drag, a press and hold, a locked screen.
        onGrabChanged: (transition, point) => {
            if (transition === PointerDevice.GrabPassive) {
                since = Date.now()
                still = true
            } else if (still) {
                still = false
                if (transition === PointerDevice.UngrabPassive && area.enabled && area.visible && Date.now() - since < Application.styleHints.mousePressAndHoldInterval)
                    area.clicked()
            }
        }
    }
}
