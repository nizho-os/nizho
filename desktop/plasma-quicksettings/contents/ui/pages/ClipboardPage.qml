// Clipboard: what was copied, newest first; the first is marked while it is what Paste gives. Pressing an older one puts it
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

    // What is cleared cannot be brought back, so it asks once, as Forget does on the Wi-Fi page.
    tail: Button {
        id: clearAll
        objectName: "clearAll"
        property bool sure: false
        t: page.t
        visible: list.count > 0
        text: sure ? i18n("Clear all copies?") : i18n("Clear all")
        // The question takes the button's place: a double click must not answer it.
        Timer { id: read; interval: 500 }
        onSureChanged: if (sure) read.restart()
        onVisibleChanged: sure = false
        onClicked: if (!sure) sure = true; else if (!read.running) { sure = false; page.clips.clear() }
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

            readonly property bool held: index === 0 && !!page.clips && page.clips.holds(model.type)

            objectName: "clip"
            visible: index < 20
            t: page.t
            line: index > 0
            iconName: picture ? "image" : "clipboard-text"
            title: !picture ? (page.clips ? page.clips.text(model) : "")
                   : size ? i18n("Picture, %1 x %2", size.width, size.height) : i18n("Picture")
            pressable: true
            checked: held
            button.Accessible.description: held ? i18n("On the clipboard now") : ""
            onClicked: { clearAll.sure = false; page.clips.use(page.clips.id(model)) }
            Icon { objectName: "mark"; visible: held; anchors.verticalCenter: parent.verticalCenter; name: "check"; size: 18; color: page.t.hi }
        }
    }
}
