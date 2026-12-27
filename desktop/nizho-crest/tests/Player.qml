import QtQuick

// Stands in for media.h.
QtObject {
    property bool available: true
    property bool live: true
    property bool hidden: false
    property string hiddenWhy: ""
    property bool playing: true
    property string title: "La mer"
    property string artist: "Claude Debussy"
    property string art: ""
    property string icon: ""
    property real length: 538000000
    property bool hasPosition: true
    property bool canPrevious: true
    property bool canNext: true
    property bool canToggle: true
    property bool canSeek: true
    property var players: []
    property var calls: []
    property int reads: 0
    property real place: 106000000
    signal positionChanged()
    function position() { reads++; return place }
    function refreshPosition() {}
    function toggle() { calls.push("toggle") }
    function previous() { calls.push("previous") }
    function seek(us) { calls.push("seek " + Math.round(us / 1000)); place = us; positionChanged() }
    function next() { calls.push("next") }
    function select(s) { calls.push("select " + s) }
}
