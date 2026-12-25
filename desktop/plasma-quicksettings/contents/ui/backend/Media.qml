// What a music or video app is playing, as it tells the desktop (MPRIS). While the screen is shared, or nobody
// can tell (`hiddenWhy`, from CaptureList.qml), it names nothing: no title, artist or app. The buttons stay.
//
// plasma-api: org.kde.plasma.private.mpris Mpris2Model currentPlayer
// plasma-api: org.kde.plasma.private.mpris PlayerContainer track artist identity playbackStatus canGoPrevious canGoNext canPause canPlay Previous Next PlayPause
// plasma-api: org.kde.plasma.private.mpris PlaybackStatus Playing Paused
//
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import org.kde.plasma.private.mpris as Mpris

QtObject {
    id: media

    property QtObject model: Mpris.Mpris2Model {}
    readonly property var player: model.currentPlayer
    readonly property bool playing: !!player && player.playbackStatus === Mpris.PlaybackStatus.Playing
    // A stopped player is not listed.
    readonly property bool present: !!player && (playing || player.playbackStatus === Mpris.PlaybackStatus.Paused)
    property string hiddenWhy: "off"        // "" = names may be shown
    readonly property bool named: present && hiddenWhy === ""
    readonly property string title: named ? String(player.track || player.identity || "") : ""
    readonly property string detail: named ? [String(player.identity || ""), String(player.artist || "")]
        .filter(function (s) { return s !== "" && s !== title }).join(", ") : ""
    readonly property bool canBack: present && player.canGoPrevious
    readonly property bool canForward: present && player.canGoNext
    readonly property bool canToggle: present && (playing ? player.canPause : player.canPlay)

    function previous() { if (player) player.Previous() }
    function next() { if (player) player.Next() }
    function toggle() { if (player) player.PlayPause() }
}
