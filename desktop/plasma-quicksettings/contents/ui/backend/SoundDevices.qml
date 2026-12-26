// Outputs, inputs and apps playing sound for the Sound page, through KDE's own volume module. Loaded with
// the page.
//
// plasma-api: org.kde.plasma.private.volume SinkModel
// plasma-api: org.kde.plasma.private.volume SourceModel
// plasma-api: org.kde.plasma.private.volume SinkInputModel
// plasma-api: org.kde.plasma.private.volume PreferredDevice sink source
// plasma-api: org.kde.plasma.private.volume PulseAudio NormalVolume
// plasma-api: org.kde.plasma.private.volume GlobalConfig raiseMaximumVolume save
// plasma-api-strings: org.kde.plasma.private.volume PulseObject name volume muted default formFactor iconName client virtualStream hasVolume volumeWritable
// plasma-api-lib: org.kde.plasma.private.volume libKF6PulseAudioQt.so
// plasma-api-lib: org.kde.plasma.private.volume libplasma-volume.so
// plasma-api-lib: org.kde.plasma.private.volume libKF6ConfigCore.so
//
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import org.kde.plasma.private.volume
import "../MenuText.js" as M

QtObject {
    id: audio

    property QtObject sinks: SinkModel {}
    property QtObject sources: SourceModel {}
    property QtObject streams: SinkInputModel {}
    property QtObject config: GlobalConfig {}

    property SoundNames words: SoundNames {}
    // The devices of both lists, for names that tell them apart.
    component Listed: Instantiator {
        delegate: QtObject {
            required property var model
            readonly property var device: audio.object(model)
        }
        property int changes: 0
        onObjectAdded: changes++
        onObjectRemoved: changes++
        readonly property var devices: {
            var found = [], seen = changes
            for (var i = 0; i < count; i++) {
                var o = objectAt(i)
                if (o && audio.real(o.device)) found.push(o.device)
            }
            return found
        }
        readonly property var names: audio.words.names(devices)
    }
    property Listed outputs: Listed { model: audio.sinks }
    property Listed inputs: Listed { model: audio.sources }

    readonly property var sink: PreferredDevice.sink
    readonly property var source: PreferredDevice.source
    readonly property bool louder: config.raiseMaximumVolume
    readonly property int maximum: louder ? 150 : 100

    function object(model) { return model.PulseObject }
    // "auto_null" is the sound server's stand-in when there is no output at all.
    // "nizho_speakers" is our own filter for a laptop's speakers, not a device; "nizho_speakers_out" is its other end.
    function real(o) { return !!o && o.name !== "auto_null" && o.name !== "nizho_speakers" && !audio.words.unplugged(o) }
    function name(o) {
        for (var list of [outputs, inputs]) {
            var i = list.devices.findIndex(function (d) { return d.name === o.name })
            if (i >= 0 && list.names[i]) return list.names[i]
        }
        return audio.words.name(o)
    }
    function chosen(o) { return o["default"] === true }
    function choose(o) { o["default"] = true }
    function kind(o) {
        var f = String(o.formFactor)
        if (f === "headphone" || f === "headset" || f === "hands-free" || audio.words.headphones(o)) return "headphones"
        return String(o.name).toLowerCase().indexOf("hdmi") >= 0 ? "monitor" : "speaker"
    }
    function percent(o) { return Math.round(o.volume * 100 / PulseAudio.NormalVolume) }
    function muted(o) { return o.muted }
    function setPercent(o, value) {
        o.volume = Math.round(value * PulseAudio.NormalVolume / 100)
        o.muted = false
    }
    function toggleMute(o) { o.muted = !o.muted }
    // An app's stream that has a volume of its own to set.
    function appStream(o) { return !!o && !o.virtualStream && o.name !== "nizho_speakers_out" && o.hasVolume && o.volumeWritable }
    function appName(o) { return audio.words.plain(o.client ? o.client.name : o.name) }
    function appIcon(o) { return M.themeIcon(o.iconName) }
    function setLouder(value) {
        config.raiseMaximumVolume = value
        config.save()
    }
}
