pragma Singleton
import QtQuick

QtObject {
    property bool inhibited: false
    function toggleInhibition() { inhibited = !inhibited }
}
