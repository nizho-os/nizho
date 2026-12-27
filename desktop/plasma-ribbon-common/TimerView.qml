// Timer, small and medium.
import QtQuick
import "Dial.js" as Dial

Card {
    id: card

    // "idle", "run", "pause" or "done".
    property string phase: "idle"
    property string remaining: "25:00"
    // Part of the length still to run, 0..1.
    property real frac: 1
    property int minutes: 25
    // The clock time it ends, was paused or ended.
    property string at
    property var tr: function (s, a, b) { return String(s).replace("%1", a).replace("%2", b) }
    signal startRequested()
    signal pauseRequested()
    signal resumeRequested()
    signal stopRequested()
    signal lengthChosen(int minutes)

    readonly property bool small: size === "S"
    readonly property string stateWord: phase === "run" ? tr("Running") : phase === "pause" ? tr("Paused")
                                      : phase === "done" ? tr("Finished") : tr("Ready")
    readonly property string line: phase === "run" ? tr("Ends %1", at)
                                 : phase === "pause" ? tr("Paused at %1", at)
                                 : phase === "done" ? tr("Finished at %1", at)
                                 : small ? tr("%1 min timer", minutes) : tr("Length in minutes")
    focusRing: false

    function primary() {
        if (phase === "run")
            pauseRequested()
        else if (phase === "pause")
            resumeRequested()
        else
            startRequested()
    }

    Label { host: card; visible: card.small; x: card.px(16); y: card.px(16); text: card.tr("Timer") }
    Label { host: card; visible: card.small; kind: "caption"; y: card.px(16); x: card.px(card.baseW - 16 - implicitWidth)
            text: card.stateWord }
    Label { host: card; objectName: "left"; visible: card.small; x: card.px(16); y: card.px(40); height: 44
            kind: "n46"; font.pixelSize: card.remaining.length > 5 ? 30 : 40; text: card.remaining }
    Label { host: card; visible: card.small; kind: "caption"; x: card.px(16); y: card.px(86); width: 128
            elide: Text.ElideRight; text: card.line }
    Btn {
        host: card; objectName: "main"; visible: card.small
        x: card.px(16); y: card.px(112)
        icon: card.phase === "run" ? "pause-fill" : card.phase === "done" ? "arrow-counter-clockwise" : "play-fill"
        label: card.phase === "run" ? card.tr("Pause") : card.phase === "pause" ? card.tr("Resume")
             : card.phase === "done" ? card.tr("Restart") : card.tr("Start")
        onActivated: card.primary()
    }
    Btn {
        host: card; objectName: "stop"; visible: card.small && (card.phase === "run" || card.phase === "pause")
        x: card.px(56); y: card.px(112); icon: "stop"; iconSize: 14; label: card.tr("Stop")
        onActivated: card.stopRequested()
    }

    Item {
        visible: !card.small
        width: card.baseW; height: card.baseH

        Image {
            objectName: "ringImage"
            x: card.px(16); y: card.px(16); width: 128; height: 128
            retainWhileLoading: true
            sourceSize: Qt.size(Math.round(128 * card.dpr * card.s), Math.round(128 * card.dpr * card.s))
            source: "data:image/svg+xml;utf8," + encodeURIComponent(Dial.ring(card.frac, card.t))
        }
        Label { host: card; kind: "time"; x: card.px(16); y: card.px(50); width: 128; horizontalAlignment: Text.AlignHCenter
                text: card.remaining }
        Label { host: card; kind: "caption"; x: card.px(16); y: card.px(80); width: 128; horizontalAlignment: Text.AlignHCenter
                text: card.tr("of %1 min", card.minutes) }
        Label { host: card; x: card.px(168); y: card.px(16); text: card.tr("Timer") }
        Label { host: card; kind: "caption"; x: card.px(168); y: card.px(34); text: card.stateWord }
        Label { host: card; kind: "caption"; x: card.px(168); y: card.px(52); width: 152; elide: Text.ElideRight; text: card.line }

        Repeater {
            model: card.phase === "idle" ? [5, 15, 25, 45] : []
            Item {
                id: preset
                required property int modelData
                required property int index
                readonly property bool chosen: modelData === card.minutes
                objectName: "preset-" + modelData
                x: card.px(168 + index * 38); y: card.px(76)
                width: 32; height: 28
                activeFocusOnTab: true
                Accessible.role: Accessible.RadioButton
                Accessible.name: card.tr("%1 min", modelData)
                Accessible.checkable: true
                Accessible.checked: chosen
                Accessible.onPressAction: card.lengthChosen(modelData)
                Keys.onSpacePressed: card.lengthChosen(modelData)
                Keys.onReturnPressed: card.lengthChosen(modelData)
                Keys.onEnterPressed: card.lengthChosen(modelData)
                Rectangle {
                    visible: preset.activeFocus
                    anchors.fill: parent; anchors.margins: -card.px(2); radius: 10
                    color: "transparent"; border.width: card.px(2); border.color: card.t.focus
                }
                Rectangle {
                    objectName: "fill"
                    anchors.fill: parent; radius: 8
                    color: presetArea.pressed ? card.t.tilep : presetArea.containsMouse ? card.t.tileh
                         : preset.chosen ? card.t.sel : "transparent"
                    border.width: card.px(1)
                    border.color: preset.chosen ? card.t.edgeh : card.t.sep
                }
                Label { host: card; kind: "body"; y: card.px(6); width: preset.width
                        horizontalAlignment: Text.AlignHCenter; text: preset.modelData }
                MouseArea { id: presetArea; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor
                            onClicked: card.lengthChosen(preset.modelData) }
            }
        }
        Pill {
            host: card; objectName: "pill"
            x: card.px(168); y: card.px(108); width: card.phase === "idle" ? 84 : card.phase === "done" ? 96 : 88
            icon: card.phase === "run" ? "pause-fill" : card.phase === "done" ? "arrow-counter-clockwise" : "play-fill"
            text: card.phase === "run" ? card.tr("Pause") : card.phase === "pause" ? card.tr("Resume")
                : card.phase === "done" ? card.tr("Restart") : card.tr("Start")
            onActivated: card.primary()
        }
        Pill {
            host: card; objectName: "second"; visible: card.phase !== "idle"
            x: card.px(card.phase === "done" ? 272 : 264); y: card.px(108); width: card.phase === "done" ? 48 : 56
            text: card.phase === "done" ? card.tr("OK") : card.tr("Stop")
            onActivated: card.stopRequested()
        }
    }
}
