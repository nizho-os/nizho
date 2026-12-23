import QtQuick

QtObject {
    property bool isSilent: false
    property var profiles: ["power-saver", "balanced", "performance"]
    property string activeProfile: "balanced"
    function setProfile(name) { activeProfile = name }
}
