import QtQuick

QtObject {
    property bool live: false
    property bool notificationsInhibitedByApplication: false
    property var notificationsInhibitedUntil
    property int saves: 0
    function revokeApplicationInhibitions() { notificationsInhibitedByApplication = false }
    function save() { saves++ }
}
