// Stand-in for the start menu's list of apps, for tests: two installed apps, a row for each one asked for.
import QtQuick

ListModel {
    property var favorites: []
    readonly property var apps: ({ "org.mozilla.firefox.desktop": "Firefox", "org.example.long.desktop": "Long Player" })
    onFavoritesChanged: {
        clear()
        for (var id of favorites) if (apps[id]) append({ display: apps[id] })
    }
    function index(row, column) { return row }
    function data(row, role) { return role === Qt.DisplayRole ? get(row).display : undefined }
}
