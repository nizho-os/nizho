pragma Singleton
import QtQuick

// The desktop's own Plasmoid object, as far as edit mode uses it.
QtObject {
    property bool immutable: false
    property QtObject configuration: QtObject { property string nizhoPlaces }
    property var contextualActions: []
    property QtObject containment: QtObject {
        property int id: 1
        property QtObject corona: QtObject { property bool editMode: false }
    }
    signal contextualActionsAboutToShow()
}
