// Display: how bright each screen is, the keyboard light, what a second screen does, and Night Light.
//
// `src` is backend/Screens.qml, loaded with the page. Choosing what a second screen does is left to KDE's
// own chooser, which also has a way back.
//
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import "../parts"

Page {
    id: page
    property var src: loader.item

    title: i18n("Display")
    settingsLabel: i18n("Display settings")
    address: "Display"

    Loader { id: loader; source: "../backend/Screens.qml" }

    Heading { t: page.t; first: true; text: i18n("Brightness") }
    Label { visible: screens.height === 0; width: 408; height: 44; px: 12; color: page.t.lo; text: i18n("No screen here can be dimmed from the menu.") }
    component ScreenRow: Item {
        id: screen
        required property var model
        property bool builtIn: false        // which group this row belongs to
        readonly property alias title: slider.title
        objectName: "screen"
        visible: page.src.internal(model) === builtIn
        width: 408
        height: 60
        Line { t: page.t; width: parent.width; visible: screen.y > 0 }
        SliderRow {
            id: slider
            t: page.t
            arrow: false
            textLeft: 36
            icon: screen.builtIn ? "laptop" : "monitor"
            title: page.src.name(screen.model) || i18n("Laptop screen")
            percent: page.src.percent(screen.model)
            onMoved: value => page.src.setPercent(screen.model, value)
        }
    }
    // The computer's own screen first, then the others.
    Column {
        id: screens
        width: 408
        Repeater {
            model: page.src ? page.src.displays : null
            delegate: ScreenRow { builtIn: true }
        }
        Repeater {
            model: page.src ? page.src.displays : null
            delegate: ScreenRow {}
        }
    }
    Item {
        objectName: "keyLight"
        visible: !!page.src && page.src.hasKeyLight
        width: 408
        height: 60
        Line { t: page.t; width: parent.width }
        SliderRow {
            objectName: "keySlider"
            t: page.t
            arrow: false
            textLeft: 36
            icon: "keyboard"
            title: i18n("Keyboard light")
            maximum: page.src ? page.src.keys.brightnessMax : 1
            step: 1
            percent: page.src ? page.src.keys.brightness : -1
            valueText: page.src ? i18n("%1 of %2", page.src.keys.brightness, page.src.keys.brightnessMax) : ""
            onMoved: value => page.src.setKeyLight(value)
        }
    }

    Item { width: 408; height: 6 }
    ListRow {
        objectName: "second"
        t: page.t
        pressable: true
        iconName: "monitor"
        title: i18n("Second screen")
        detail: i18n("Choose: extend, mirror or one screen only")
        onClicked: page.requested("screens")
        Icon { name: "caret-right"; size: 16; color: page.t.lo }
    }
    ListRow {
        objectName: "night"
        t: page.t
        pressable: !!page.src && !page.src.nightOn
        iconName: "moon"
        title: i18n("Night light")
        detail: !page.src ? i18n("Unavailable")
              : !page.src.nightOn ? i18n("Not turned on. Opens Settings.")
              : page.src.nightPaused ? i18n("Paused")
              : page.src.nightWarming ? i18n("Warmer colours now") : i18n("On. Starts on its schedule.")
        onClicked: page.requested("nightlight")
        MenuSwitch {
            objectName: "nightSwitch"
            t: page.t
            visible: !!page.src && page.src.nightOn
            on: !!page.src && !page.src.nightPaused
            label: i18n("Night light")
            onClicked: page.src.pauseNight()
        }
        Icon { visible: !!page.src && !page.src.nightOn; name: "caret-right"; size: 16; color: page.t.lo }
    }
}
