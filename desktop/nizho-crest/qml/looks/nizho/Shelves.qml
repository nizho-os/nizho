import QtQuick

// A row of things that can be longer than the panel: it goes sideways, by wheel, by touch and with the thing that
// has the keyboard. The panel's own edge cuts it. One stop for the keyboard: Left and Right go from thing to thing.
Flickable {
    id: row
    property var shell
    property var spots: []            // [{ x, w }]
    property int count: spots.length
    property int current: 0           // the thing that has, or would get, the keyboard
    property bool atEnd: false        // it opens at its last thing
    readonly property bool longer: contentWidth > width + 0.5
    function s(v) { return Math.round(v * shell.dpr) / shell.dpr }
    signal moved(int index)

    contentHeight: height
    flickableDirection: Flickable.HorizontalFlick
    boundsBehavior: Flickable.StopAtBounds
    interactive: longer
    onMovementEnded: contentX = s(contentX)
    function most() { return Math.floor(Math.max(0, contentWidth - width) * shell.dpr) / shell.dpr }
    // one entry for each thing: a thing that comes or goes leaves the others, and their pictures, as they are
    readonly property ListModel places: ListModel { }
    function fit() { while (places.count < count) places.append({ kept: true }); if (places.count > count) places.remove(count, places.count - count) }
    Component.onCompleted: fit()
    // until somebody scrolls, the row stays at the end it opened with, whatever width the pictures turn out to have
    property bool touched: false
    function rest() { if (!touched) contentX = atEnd ? most() : 0; else if (contentX > most()) contentX = most() }
    onContentWidthChanged: rest()
    onWidthChanged: rest()
    onMovementStarted: touched = true

    function go(to) {
        touched = true
        to = s(Math.max(0, Math.min(most(), to)))
        slide.stop()
        if (shell.reduced || !visible) { contentX = to; return }
        slide.from = contentX; slide.to = to; slide.start()
    }
    NumberAnimation { id: slide; target: row; property: "contentX"; duration: 180; easing.type: Easing.OutCubic }
    function show(i) {
        var a = spots[i]
        if (!a || !longer) return
        var left = slide.running ? slide.to : contentX
        if (a.x - 24 < left) go(a.x - 24)
        else if (a.x + a.w + 24 > left + width) go(a.x + a.w + 24 - width)
    }
    function step(by) {
        var n = Math.max(0, Math.min(count - 1, current + by))
        shell.keyboardUsed = true
        current = n
        show(n)
        moved(n)
    }
    onCountChanged: { fit(); if (current >= count) current = Math.max(0, count - 1) }

    WheelHandler {
        enabled: row.longer
        acceptedDevices: PointerDevice.Mouse | PointerDevice.TouchPad
        orientation: Qt.Vertical
        onWheel: (e) => {
            var by = e.pixelDelta.y !== 0 ? e.pixelDelta.y : e.angleDelta.y
            if (e.pixelDelta.y !== 0) { row.touched = true; slide.stop(); row.contentX = row.s(Math.max(0, Math.min(row.most(), row.contentX - by))) }
            else row.go((slide.running ? slide.to : row.contentX) - by)
        }
    }
}
