import QtQuick

// The real one calls the signal handler named dbus<Member>; a test calls that signal itself.
QtObject {
    property int busType
    property string service
    property string path
    property string iface
    property bool enabled: true
}
