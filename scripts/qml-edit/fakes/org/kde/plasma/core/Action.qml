import QtQuick

QtObject {
    property string text
    property bool visible: true
    property bool isSeparator: false
    property ActionIcon icon: ActionIcon { }
    signal triggered()
}
