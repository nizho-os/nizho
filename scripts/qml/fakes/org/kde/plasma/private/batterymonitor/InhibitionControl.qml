import QtQuick

// Made-up: one video player keeping the computer awake.
QtObject {
    property bool isSilent: false
    property bool isManuallyInhibited: false
    property var calls: []
    property var requestedInhibitions: [{ appName: "org.kde.dragonplayer", prettyName: "Dragon Player", reason: "Playing a video", allowed: true }]
    function setInhibitionAllowed(app, reason, allowed) { calls.push([app, reason, allowed]) }
    function inhibit(reason) { isManuallyInhibited = true }
    function uninhibit() { isManuallyInhibited = false }
}
