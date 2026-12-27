// The Dot media tile (2 x 1, inverted): title, a second line, a 30-dot progress bar and previous, play or pause, next.
// `view` is text.js's view(): nothing here is drawn from a value the player did not report. Idle keeps the playing
// tile's rows so nothing moves when a track starts; a control the player cannot do is faint and not clickable.
import QtQuick
import org.nizho.dot
import "text.js" as Rules

DotTile {
    id: tile
    kind: "inv"
    interactive: true
    required property var view
    required property var tr
    signal previous()
    signal playPause()
    signal next()

    readonly property bool playing: view.mode === "playing"
    // The faint colour of a control that cannot be used: the tile's own unlit-dot colour is too faint for icons.
    readonly property color faint: tile.sub

    Accessible.role: Accessible.Pane
    Accessible.name: Rules.accessibleName(view, tr)

    Keys.onSpacePressed: if (view.playEnabled) tile.playPause()
    Keys.onReturnPressed: if (view.playEnabled) tile.playPause()
    Keys.onEnterPressed: if (view.playEnabled) tile.playPause()
    Keys.onLeftPressed: if (view.prevEnabled) tile.previous()
    Keys.onRightPressed: if (view.nextEnabled) tile.next()

    DotLabel {
        id: titleLabel
        objectName: "title"
        x: Dot.padding
        y: Dot.snap(Dot.capY, tile.dpr)
        width: parent.width - Dot.padding * 2
        text: tile.view.title
        color: tile.fg
        elide: Text.ElideRight
    }
    DotLabel {
        id: lineLabel
        objectName: "line2"
        x: Dot.padding
        y: Dot.snap(Dot.capY + 38, tile.dpr)
        width: parent.width - Dot.padding * 2
        text: tile.view.line2
        color: tile.sub
        elide: Text.ElideRight
    }
    DotBar {
        id: bar
        objectName: "progress"
        x: Dot.padding
        y: Dot.snap(Dot.capY + 80, tile.dpr)
        count: Rules.DOTS
        on: tile.view.lit
        fg: tile.fg
        dim: tile.dim
        Accessible.ignored: true
    }

    // One control: an icon box of 24 cells at 2 px (48 x 48) with a larger hit area.
    component Control: Item {
        id: control
        property string glyph: "play"
        property bool bar: false
        property bool mirror: false
        property bool enabledControl: true
        property string label
        signal activated()
        width: 48; height: 48
        Accessible.role: Accessible.Button
        Accessible.name: label
        Accessible.onPressAction: if (enabledControl) control.activated()
        DotIcon {
            id: ic
            name: control.glyph
            fg: control.enabledControl ? tile.fg : tile.faint
            transform: Scale { origin.x: ic.width / 2; xScale: control.mirror ? -1 : 1 }
            // The skip controls are the play glyph with a two-cell bar on its far side (the approved still).
            Item {
                visible: control.bar
                x: (ic.litX + ic.litW + 1) * ic.unit
                y: ic.litY * ic.unit
                width: 2 * ic.unit
                height: ic.litH * ic.unit
                Rectangle { anchors.fill: parent; color: ic.fg; antialiasing: false }
            }
        }
        MouseArea {
            x: -12; y: -4; width: parent.width + 24; height: parent.height + 8
            enabled: control.enabledControl
            cursorShape: control.enabledControl ? Qt.PointingHandCursor : Qt.ArrowCursor
            onClicked: { tile.forceActiveFocus(); control.activated() }
        }
    }

    Row {
        id: controls
        spacing: 40
        x: Dot.snap((tile.width - width) / 2, tile.dpr)
        y: Dot.snap(tile.height - Dot.padding - 48, tile.dpr)
        Control {
            objectName: "previous"
            glyph: "play"; bar: true; mirror: true
            label: tile.tr("Previous track")
            enabledControl: tile.view.prevEnabled
            onActivated: tile.previous()
        }
        Control {
            objectName: "playPause"
            glyph: tile.playing ? "pause" : "play"
            label: tile.playing ? tile.tr("Pause") : tile.tr("Play")
            enabledControl: tile.view.playEnabled
            onActivated: tile.playPause()
        }
        Control {
            objectName: "next"
            glyph: "play"; bar: true
            label: tile.tr("Next track")
            enabledControl: tile.view.nextEnabled
            onActivated: tile.next()
        }
    }
}
