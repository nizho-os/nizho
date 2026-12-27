import QtQuick
import "../qml/looks/nizho"

// A page for the tests of the strip: one control, and a timer as a page with live data has.
Page {
    id: page
    property int ticks: 0
    function focusFirst() { spot.forceActiveFocus(Qt.TabFocusReason); return true }
    Timer { interval: 10; repeat: true; running: page.showing; onTriggered: page.ticks++ }
    Item { id: spot; objectName: "spot"; width: 10; height: 10; activeFocusOnTab: true }
}
