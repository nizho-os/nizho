// Sound: where it plays and records, how loud, and each app that is playing.
//
// `src` is backend/SoundDevices.qml, loaded with the page.
//
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import "../parts"

Page {
    id: page
    property var src: loader.item

    readonly property bool hasOutput: !!src && src.real(src.sink)
    readonly property bool hasInput: !!src && !!src.source

    title: i18n("Sound")
    settingsLabel: i18n("Sound settings")
    address: "Sound"

    Loader { id: loader; source: "../backend/SoundDevices.qml" }

    component Choice: ListRow {
        id: choice
        required property var model
        readonly property var device: page.src.object(model)
        t: page.t
        line: false
        visible: page.src.real(device)
        radio: true
        pressable: true
        title: page.src.name(device)
        checked: page.src.chosen(device)
        onClicked: page.src.choose(device)
    }
    component Level: SliderRow {
        property var device
        t: page.t
        arrow: false
        muteButton: true
        textLeft: 44
        maximum: page.src ? page.src.maximum : 100
        muted: !!device && page.src.muted(device)
        onMoved: value => page.src.setPercent(device, value)
        onMuteClicked: page.src.toggleMute(device)
    }

    Heading { t: page.t; first: true; text: i18n("Play through") }
    Label { visible: !page.hasOutput; width: 408; height: 44; px: 12; color: page.t.lo; text: i18n("No sound output") }
    Repeater {
        model: page.src ? page.src.sinks : null
        delegate: Choice {
            objectName: "output"
            iconName: page.src.kind(device) === "speaker" ? "speaker-high" : page.src.kind(device)
        }
    }
    Level {
        objectName: "volume"
        visible: page.hasOutput
        device: page.hasOutput ? page.src.sink : null
        icon: muted ? "speaker-x" : "speaker-high"
        title: i18n("Volume")
        percent: page.hasOutput ? page.src.percent(page.src.sink) : -1
        muteLabel: i18n("Mute")
    }

    Heading { t: page.t; visible: page.hasInput; text: i18n("Microphone") }
    Repeater {
        model: page.src ? page.src.sources : null
        delegate: Choice { objectName: "input"; iconName: "microphone" }
    }
    Level {
        objectName: "micVolume"
        visible: page.hasInput
        device: page.hasInput ? page.src.source : null
        icon: "microphone"
        title: muted ? i18n("Microphone, muted") : i18n("Microphone volume")
        percent: page.hasInput ? page.src.percent(page.src.source) : -1
        muteLabel: i18n("Mute the microphone")
    }

    Heading { t: page.t; visible: apps.height > 0; text: i18n("Apps playing sound") }
    Column {
        id: apps
        width: 408
        Repeater {
            model: page.src ? page.src.streams : null
            delegate: Item {
                id: app
                objectName: "app"
                required property var model
                readonly property var stream: page.src.object(model)
                readonly property alias title: slider.title
                visible: page.src.appStream(stream)
                width: 408
                height: 60
                Line { t: page.t; width: parent.width; visible: app.y > 0 }
                SliderRow {
                    id: slider
                    t: page.t
                    arrow: false
                    textLeft: 36
                    maximum: page.src.maximum
                    appIcon: page.src.appIcon(app.stream)
                    title: page.src.appName(app.stream)
                    percent: page.src.percent(app.stream)
                    muted: page.src.muted(app.stream)
                    onMoved: value => page.src.setPercent(app.stream, value)
                }
            }
        }
    }

    ListRow {
        objectName: "louder"
        t: page.t
        title: i18n("Allow louder than 100%")
        detail: i18n("Can harm speakers. Use it for a short time.")
        MenuSwitch {
            objectName: "louderSwitch"
            t: page.t
            on: !!page.src && page.src.louder
            label: i18n("Allow louder than 100%")
            onClicked: page.src.setLouder(!page.src.louder)
        }
    }
}
