// Media, small and medium: what the app reports, with its controls.
import QtQuick

Card {
    id: card

    property bool present: false
    property bool playing: false
    property string app
    property string title
    property string artist
    property string art
    // Microseconds turned to text by the caller; frac is the part played.
    property string elapsed
    property string total
    property real frac: 0
    // Why the title is not named: "shared" while the screen is shared or recorded, "" when it is named, anything
    // else when nobody can tell.
    property string hiddenWhy
    property bool canPrevious: true
    property bool canNext: true
    property bool canToggle: true
    property var tr: function (s, a, b) { return String(s).replace("%1", a).replace("%2", b) }
    signal playPauseRequested()
    signal previousRequested()
    signal nextRequested()

    readonly property bool small: size === "S"
    readonly property bool named: hiddenWhy === ""
    readonly property string heading: named ? title : tr("Title hidden")
    readonly property string reason: hiddenWhy === "shared" ? tr("The screen is shared or recorded")
                                                             : tr("Can't tell if the screen is shared")
    focusRing: false

    Cover {
        host: card; objectName: "cover"
        x: card.px(16); y: card.px(16)
        art: card.present ? card.art : ""
        size: card.small ? 56 : 128
        corner: card.small ? 10 : 12
        note: card.small ? 24 : 40
    }

    Item {
        visible: card.small
        width: card.baseW; height: card.baseH
        Label { host: card; visible: !card.present; x: card.px(16); y: card.px(92); text: card.tr("Media") }
        Label { host: card; visible: !card.present; kind: "caption"; x: card.px(16); y: card.px(110)
                text: card.tr("No app is playing") }
        Btn {
            host: card; objectName: "toggle"; visible: card.present; enabled: card.canToggle
            x: card.px(108); y: card.px(26); size: 36
            icon: card.playing ? "pause-fill" : "play-fill"
            label: card.playing ? card.tr("Pause") : card.tr("Play")
            onActivated: card.playPauseRequested()
        }
        Label { host: card; visible: card.present; x: card.px(16); y: card.px(86); width: 128; elide: Text.ElideRight
                text: card.heading }
        Label { host: card; objectName: "why"; visible: card.present && !card.named; kind: "caption"; x: card.px(16); y: card.px(104)
                width: 128; height: 34; wrapMode: Text.WordWrap; text: card.reason }
        Label { host: card; objectName: "sub"; visible: card.present && card.named; kind: "caption"; x: card.px(16); y: card.px(104)
                width: 128; elide: Text.ElideRight; text: card.playing ? card.artist : card.tr("Paused") }
        Bar { host: card; visible: card.present && card.named && card.total !== ""; x: card.px(16); y: card.px(132); width: 128; frac: card.frac }
    }

    Item {
        visible: !card.small
        width: card.baseW; height: card.baseH

        Label { host: card; visible: !card.present; x: card.px(160); y: card.px(16); text: card.tr("Media") }
        Label { host: card; visible: !card.present; kind: "caption"; x: card.px(160); y: card.px(34); text: card.tr("No app is playing") }
        Label { host: card; visible: !card.present; kind: "caption"; x: card.px(160); y: card.px(112); text: card.tr("Music and video from apps") }
        Label { host: card; visible: !card.present; kind: "caption"; x: card.px(160); y: card.px(128); text: card.tr("show here") }

        Item {
            visible: card.present
            width: card.baseW; height: card.baseH
            Label { host: card; objectName: "app"; kind: "caption"; x: card.px(160); y: card.px(16); width: 160; elide: Text.ElideRight
                    text: !card.named ? (card.playing ? card.tr("Media") : card.tr("Paused"))
                        : card.playing ? card.app : card.tr("%1 · Paused", card.app) }
            Label { host: card; kind: "strong"; x: card.px(160); y: card.px(34); width: 160; elide: Text.ElideRight; text: card.heading }
            Label { host: card; visible: card.named; kind: "caption"; x: card.px(160); y: card.px(54); width: 160; elide: Text.ElideRight; text: card.artist }
            Label { host: card; visible: !card.named; kind: "caption"; x: card.px(160); y: card.px(54); width: 160; height: 34
                    wrapMode: Text.WordWrap; text: card.reason }
            Bar { host: card; visible: card.named && card.total !== ""; x: card.px(160); y: card.px(82); width: 160; frac: card.frac }
            Label { host: card; visible: card.named && card.total !== ""; kind: "caption"; x: card.px(160); y: card.px(92); text: card.elapsed }
            Label { host: card; visible: card.named && card.total !== ""; kind: "caption"; x: card.px(card.baseW - 16 - implicitWidth); y: card.px(92)
                    text: card.total }
            Btn { host: card; objectName: "previous"; filled: false; enabled: card.canPrevious; x: card.px(168); y: card.px(108)
                  icon: "skip-back-fill"; label: card.tr("Previous"); onActivated: card.previousRequested() }
            Btn { host: card; objectName: "toggleMedium"; enabled: card.canToggle; x: card.px(222); y: card.px(108); size: 36
                  icon: card.playing ? "pause-fill" : "play-fill"; label: card.playing ? card.tr("Pause") : card.tr("Play")
                  onActivated: card.playPauseRequested() }
            Btn { host: card; objectName: "next"; filled: false; enabled: card.canNext; x: card.px(280); y: card.px(108)
                  icon: "skip-forward-fill"; label: card.tr("Next"); onActivated: card.nextRequested() }
        }
    }
}
