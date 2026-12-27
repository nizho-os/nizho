// The media player Plasma's media applet would control (MPRIS). While the screen is shared, or nobody can tell
// (CaptureSource.qml), it names nothing: no title, artist, app or cover. The buttons stay.
//
// plasma-api: org.kde.plasma.private.mpris Mpris2Model currentPlayer
// plasma-api: org.kde.plasma.private.mpris PlayerContainer track artist identity desktopEntry artUrl position length playbackStatus canGoPrevious canGoNext canPause canPlay Previous Next PlayPause updatePosition
// plasma-api: org.kde.plasma.private.mpris PlaybackStatus Stopped Playing
// plasma-api: org.kde.plasma.private.kicker SimpleFavoritesModel favorites
//
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import org.kde.plasma.private.kicker as Kicker
import org.kde.plasma.private.mpris as Mpris
import "MediaMath.js" as MediaMath

Item {
    id: data

    // False stops asking the player for its position: set it when nobody can see the widget.
    property bool shown: true
    // How often to ask, in milliseconds.
    property int step: 1000
    readonly property var player: model.currentPlayer
    readonly property bool present: !!player && (player.playbackStatus !== Mpris.PlaybackStatus.Stopped || player.track !== "")
    readonly property bool playing: present && player.playbackStatus === Mpris.PlaybackStatus.Playing
    // "" when names may be shown, else why not: "shared", "off" or "unread".
    property string hiddenWhy: source.titlesHidden
    readonly property bool named: present && hiddenWhy === ""
    // The installed app's own name goes before what the player calls itself (Firefox: "Mozilla org.mozilla.firefox").
    // The start menu's model looks the app up by a name with no path in it; it has no row for an app that isn't there.
    readonly property string app: !named ? "" : installed.favorites.length && installed.count
        ? String(installed.data(installed.index(0, 0), Qt.DisplayRole)) : MediaMath.clean(player.identity)
    readonly property string title: named ? MediaMath.clean(player.track) || app : ""
    readonly property string artist: named ? MediaMath.clean(player.artist) : ""
    readonly property string art: named ? MediaMath.localArt(player.artUrl) : ""
    readonly property real position: present ? player.position : 0
    readonly property real length: present ? player.length : 0
    readonly property bool canPrevious: present && player.canGoPrevious
    readonly property bool canNext: present && player.canGoNext
    readonly property bool canToggle: present && (playing ? player.canPause : player.canPlay)

    function playPause() { if (canToggle) player.PlayPause() }
    function previous() { if (canPrevious) player.Previous() }
    function next() { if (canNext) player.Next() }

    CaptureSource { id: source }
    Mpris.Mpris2Model { id: model }
    Kicker.SimpleFavoritesModel {
        id: installed
        readonly property string entry: data.named ? String(data.player.desktopEntry || "") : ""
        favorites: /^[A-Za-z0-9_][A-Za-z0-9._-]{0,199}$/.test(entry) ? [entry + ".desktop"] : []
    }

    // Players do not announce the position while playing, so it is asked for: only while something plays, and only
    // while the widget can be seen.
    Timer {
        interval: data.step
        repeat: true
        triggeredOnStart: true
        running: data.playing && data.shown
        onTriggered: data.player.updatePosition()
    }
}
