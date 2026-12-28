// What the menu calls a sound device: plain words for a part of this computer's own sound card, else the
// sound server's description. Settings has the same words (nizho-sound/src/graph.rs, plain_name and
// tell_apart); scripts/qml/sound-name-cases.js holds both to them. `o` is a sink or a source.
//
// plasma-api: org.kde.plasma.private.volume Port Speaker Headphones Mic HDMI Available Unavailable
// plasma-api-strings: org.kde.plasma.private.volume name description formFactor pulseProperties ports activePortIndex type availability default
// plasma-api-lib: org.kde.plasma.private.volume libKF6PulseAudioQt.so
//
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import org.kde.plasma.private.volume

QtObject {
    // The part of the computer's own card that is in use; null for USB, Bluetooth and the like.
    function port(o) {
        var bus = (o.pulseProperties || {})["device.bus"] || ""
        var own = bus === "pci" || bus === "" && String(o.formFactor) === "internal"
        return own && o.ports && o.ports[o.activePortIndex] || null
    }

    // "yes", "no" or "unknown", as the sound card reports it. A part that is always there reads as unknown.
    function plugged(o) {
        var p = port(o)
        return p && p.availability === Port.Available ? "yes" : p && p.availability === Port.Unavailable ? "no" : "unknown"
    }

    // A screen output with no screen on it. One that sound is sent to stays in the list, and so does "unknown".
    function unplugged(o) {
        var p = port(o)
        return !!p && p.type === Port.HDMI && plugged(o) === "no" && o["default"] !== true
    }

    function headphones(o) {
        var p = port(o)
        return !!p && p.type === Port.Headphones
    }

    // A name from a device or an app as one line, without the marks that reorder the text around them: what
    // plain_text (nizho-shell-common) does in Settings.
    function plain(text) {
        return String(text || "").replace(/[\u0000-\u001f\u007f-\u009f\u00ad\u061c\u200b\u200e\u200f\u2028-\u202e\u2060-\u206f\ufeff]/g, "")
    }

    function name(o) {
        var p = port(o)
        var said = plain(p && p.description)
        if (said === "") return plain(o.description)
        if (p.type === Port.Speaker) return "Built-in speakers"
        if (p.type === Port.Headphones) return "Headphones"
        if (p.type === Port.HDMI) return ("Screen " + said.replace(/[^0-9]/g, "")).trim()
        // From the sound server's words alone: whether a plug is in does not tell a socket from a built-in one.
        if (p.type === Port.Mic) {
            if (/Internal|Digital/.test(said)) return "Built-in microphone"
            var place = /^(Front|Rear|Dock|Headset|External) Microphone$/.exec(said)
            return place ? place[1] + " microphone" : "Microphone"
        }
        return said
    }

    // The name of each device of one list, no two the same.
    function names(devices) {
        var order = devices.map(function (o, i) { return i }).sort(function (a, b) {
            return devices[a].name < devices[b].name ? -1 : devices[a].name > devices[b].name ? 1 : 0
        })
        var said = devices.map(name)
        var mics = order.filter(function (i) { return said[i] === "Built-in microphone" })
        if (mics.length > 1) mics.forEach(function (i) {
            var word = /digital/i.test(devices[i].description) ? "digital" : /stereo/i.test(devices[i].description) ? "stereo" : ""
            if (word !== "") said[i] += ", " + word
        })
        var taken = []
        order.forEach(function (i) {
            var plain = said[i], n = 1
            while (taken.indexOf(said[i]) >= 0) said[i] = plain + " (" + ++n + ")"
            taken.push(said[i])
        })
        return said
    }
}
