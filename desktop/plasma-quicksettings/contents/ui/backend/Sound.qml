// The default sound output, through KDE's own volume module.
//
// plasma-api: org.kde.plasma.private.volume PreferredDevice sink
// plasma-api: org.kde.plasma.private.volume PulseAudio NormalVolume
// plasma-api: org.kde.plasma.private.volume Sink name volume muted
// plasma-api-lib: org.kde.plasma.private.volume libKF6PulseAudioQt.so
//
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import org.kde.plasma.private.volume

QtObject {
    property SoundNames names: SoundNames {}
    readonly property var sink: PreferredDevice.sink
    // "auto_null" is the sound server's stand-in when there is no output at all.
    readonly property bool hasOutput: !!sink && sink.name !== "auto_null"
    readonly property string name: hasOutput ? names.name(sink) : ""
    readonly property int percent: hasOutput ? Math.round(sink.volume * 100 / PulseAudio.NormalVolume) : -1
    readonly property bool muted: hasOutput && sink.muted

    function setPercent(value) {
        if (!hasOutput) return
        sink.volume = Math.round(value * PulseAudio.NormalVolume / 100)
        sink.muted = false
    }
    function toggleMute() { if (hasOutput) sink.muted = !sink.muted }
}
