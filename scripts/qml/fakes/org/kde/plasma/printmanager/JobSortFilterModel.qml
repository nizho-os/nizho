import QtQuick

// Stand-in: passes the jobs through.
ListModel {
    id: filter
    property var sourceModel: null
    property int activeCount: sourceModel ? sourceModel.count : 0
    function copy() { clear(); for (var i = 0; sourceModel && i < sourceModel.count; i++) append(sourceModel.get(i)) }
    property var watch: Connections { target: filter.sourceModel; function onCountChanged() { filter.copy() } }
    onSourceModelChanged: Qt.callLater(copy)
}
