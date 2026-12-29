// Stand-in for what is on the clipboard, for tests: only the kinds it is offered as.
import QtQuick

QtObject {
    property var formats: ["text/plain", "text/plain;charset=utf-8", "UTF8_STRING"]
}
