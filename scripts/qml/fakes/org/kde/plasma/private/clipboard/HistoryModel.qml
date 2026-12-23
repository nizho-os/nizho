// Stand-in for Klipper's history, for tests: made-up entries.
import QtQuick

ListModel {
    id: model
    function moveToTop(uuid) {
        for (var i = 0; i < count; i++) if (get(i).uuid === uuid) { move(i, 0, 1); return }
    }
    function clearHistory() { clear() }

    Component.onCompleted: {
        append({ uuid: "a", type: 2, display: "Meet at 5, platform 2", imageSize: { width: 0, height: 0 } })
        append({ uuid: "b", type: 8, display: "https://docs.fedoraproject.org", imageSize: { width: 0, height: 0 } })
        append({ uuid: "c", type: 4, display: "", imageSize: { width: 1440, height: 900 } })
    }
}
