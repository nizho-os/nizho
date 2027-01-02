import QtQuick
import "Icons.js" as Icons
import "ago.js" as Ago

// What the controls on Home say and do: the two radios, sound, brightness, battery, timer, notifications, and the last copied item if
// the user switched that on. The readers are those of the menu at the top right, and so are the rules. It lives only
// while Home is on the screen. While the screen is shared or recorded, or nobody can tell, no network or device name.
Item {
    id: info
    property var shell
    property bool shown: false
    readonly property bool hidden: !!shell.media && !!shell.media.hidden
    visible: false
    property Readings sys: Readings { shell: info.shell; controls: true }
    property TimerNow now: TimerNow { shell: info.shell; shown: info.shown }

    // ---- Wi-Fi, or the cable on a computer without a Wi-Fi card ----
    readonly property var net: sys.net
    readonly property bool hasNet: !!net && (net.hasWifi || net.hasWired)
    readonly property bool cable: hasNet && !net.hasWifi
    readonly property bool netSwitch: hasNet && !cable && net.canSwitch
    readonly property bool netOn: hasNet && (cable ? net.wired : net.wifiOn)
    readonly property string netName: cable ? "Cable" : "Wi-Fi"
    readonly property string netNote: !hasNet ? "" : cable ? (net.wired ? "Connected" : "Not connected")
        : !net.wifiOn && net.airplane ? "Airplane mode" : !net.canSwitch ? "Off by a switch"
        : !net.wifiOn ? (net.wired ? "Off, cable connected" : "Off")
        : net.wifiName !== "" ? (hidden ? "Connected" : net.wifiName) : net.wired ? "Cable connected" : "Not connected"
    readonly property string netPath: !hasNet ? "" : cable ? Icons.byName["network"] : net.wifiOn && net.canSwitch ? Icons.wifiBold : Icons.wifiSlashBold
    function switchNet() { if (netSwitch) net.setWifi(!net.wifiOn) }

    // ---- Bluetooth ----
    readonly property var bt: sys.bluetooth
    readonly property bool hasBt: !!bt && bt.hasAdapter
    readonly property bool btOn: hasBt && bt.on
    readonly property string btNote: !hasBt ? "" : !bt.on ? "Off" : bt.connected > 1 ? bt.connected + " devices"
        : bt.connected === 1 ? (hidden ? "1 device" : bt.deviceName) : "On, no device"
    function switchBt() { if (hasBt) bt.setOn(!bt.on) }

    // ---- battery ----
    readonly property string percent: sys.hasBattery ? sys.battery.percent + " %" : ""
    readonly property string batteryNote: {
        if (!sys.hasBattery) return ""
        var it = sys.battery, d = sys.menu.duration(it.remaining), time = !d ? "" : d[0] > 0 ? d[0] + " h " + d[1] + " min" : d[1] + " min"
        return it.full ? "Full" : it.charging ? (time ? "Full in about " + time : "Charging") : it.pluggedIn ? "Plugged in" : time ? "About " + time + " left" : "On battery"
    }
    readonly property string batteryPath: sys.hasBattery ? Icons.byName[sys.batteryIcon] || "" : ""

    // ---- the notifications nobody has looked at yet: their number alone, from quick settings. -1: nobody told it. ----
    readonly property int notes: shell.host && shell.host.notes !== undefined ? shell.host.notes : -1
    readonly property bool hasNotes: notes >= 0
    readonly property string notesText: notes > 99 ? "99+" : "" + notes
    readonly property string notesNote: notes === 1 ? "Notification" : "Notifications"
    readonly property string notesSaid: notesNote + ", " + (notes > 0 ? notes + " new" : "none new")
    function openNotes() { shell.host.showNotes(shell.win); shell.closePanel() }

    // ---- the last thing that was copied (off unless switched on) ----
    readonly property bool wantsClip: !!shell.host && shell.host.homeClipboard === true && !!shell.clips
    property bool asked: false
    function ask(on) {
        asked = on
        if (shell && shell.clips) shell.clips.homeOpen = on && wantsClip
    }
    onWantsClipChanged: ask(shown)
    onShownChanged: ask(shown)
    Component.onCompleted: ask(shown)
    Component.onDestruction: ask(false)
    property double clock: Date.now()
    Timer { interval: 30000; repeat: true; triggeredOnStart: true; running: info.shown && !!info.clip; onTriggered: info.clock = Date.now() }
    readonly property var clip: wantsClip && shell.clips.last.id ? shell.clips.last : null
    readonly property string clipText: !clip ? "" : clip.kind === "image" ? "Picture" : String(clip.text || "").replace(/\s+/g, " ")
    readonly property string clipNote: !clip ? "" : clip.when ? "Copied " + Ago.ago(clip.when, Math.max(clip.when, clock)) : "Copied"
}
