import QtQuick

// Stand-in: starts nothing, only remembers what it was asked to run.
QtObject {
    property string engine
    property var sources: []
    signal newData(string source, var data)
    function connectSource(source) { sources = sources.concat([source]) }
    function disconnectSource(source) {}
}
