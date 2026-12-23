// Clipboard: what was copied, newest first; the first is what Paste gives. Pressing an older one puts it
// back on the clipboard. The list and what it keeps are Klipper's.
//
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import "../parts"

Page {
    id: page
    property var clips: null

    title: i18n("Clipboard")
    settingsLabel: i18n("Clipboard settings")
    address: "Clipboard"

    tail: Button {
        objectName: "clearAll"
        t: page.t
        visible: list.count > 0
        text: i18n("Clear all")
        onClicked: page.clips.clear()
    }

    Label {
        visible: list.count === 0
        width: 408
        height: 44
        text: page.clips ? i18n("The clipboard history is empty.") : i18n("Unavailable")
        color: page.t.lo
    }
    Repeater {
        id: list
        model: page.clips ? page.clips.model : null
        delegate: ListRow {
            required property var model
            required property int index
            readonly property bool picture: !!page.clips && page.clips.isPicture(model)
            readonly property var size: page.clips ? page.clips.size(model) : undefined

            objectName: "clip"
            visible: index < 20
            t: page.t
            line: index > 0
            iconName: picture ? "image" : "clipboard-text"
            title: !picture ? (page.clips ? page.clips.text(model) : "")
                   : size ? i18n("Picture, %1 x %2", size.width, size.height) : i18n("Picture")
            pressable: true
            checked: index === 0
            button.Accessible.description: index === 0 ? i18n("On the clipboard now") : ""
            onClicked: page.clips.use(page.clips.id(model))
            Icon { visible: index === 0; anchors.verticalCenter: parent.verticalCenter; name: "check"; size: 18; color: page.t.hi }
        }
    }
}
