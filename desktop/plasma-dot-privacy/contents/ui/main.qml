// Dot privacy: what nizho-privacy-dots (session bus) and nizhod (system bus) report, as one tile. Read-only.
// Camera and microphone come from org.nizho.PrivacyIndicator; encrypted DNS and the firewall from nizhod. Either
// service may be missing, and then its rows say UNKNOWN: absence is never "nobody is using it" or "it is on".
import QtQuick
import org.kde.plasma.plasmoid
import org.kde.plasma.core as PlasmaCore
import org.kde.plasma.workspace.dbus as DBus
import org.nizho.dot
import org.nizho.widgets as Widgets
import "text.js" as Privacy
import "Captures.js" as Captures

PlasmoidItem {
    id: root
    Plasmoid.backgroundHints: PlasmaCore.Types.NoBackground
    preferredRepresentation: fullRepresentation

    Widgets.CaptureSource { id: capture }
    Widgets.WidgetScene { id: scene }
    DBus.Properties {
        id: nizhodProps
        busType: DBus.BusType.System
        service: "org.nizho.nizhod"; path: "/org/nizho/nizhod"; iface: "org.nizho.nizhod"
        onRefreshed: root.readNizhod()
    }
    DBus.DBusServiceWatcher {
        id: nizhodWatch
        busType: DBus.BusType.System
        watchedService: "org.nizho.nizhod"
        onRegisteredChanged: { if (registered) nizhodProps.updateAll(); else root.nizhod = null }
    }

    // nizhod, or null while it does not answer. A property it did not send stays undefined (never true).
    property var nizhod: null
    function readNizhod() {
        if (!nizhodWatch.registered) { root.nizhod = null; return }
        var p = nizhodProps.properties, out = {}
        var names = ["DnsStatus", "Firewall", "PhoneLinkAtHome", "RemoteLoginAtHome", "LastCheck"]
        for (var i = 0; i < names.length; i++) {
            var v = p[names[i]]
            if (v !== undefined && v !== null && typeof v === "object" && v.value !== undefined) v = v.value
            out[names[i]] = v
        }
        out.DnsOwn = Privacy.ownDns(p.Settings)
        root.nizhod = out
    }
    // nizhod sends no change signals, so it is asked again every 30 s (the same as the top-bar pill) while someone can
    // see the tile, and at once when it comes into view.
    Timer { interval: 30000; running: nizhodWatch.registered && scene.shown; repeat: true; triggeredOnStart: true; onTriggered: { nizhodProps.updateAll(); root.now = Date.now() } }

    // The camera and microphone list, or null when nizho-privacy-dots is not running or its last look failed.
    // Null (UNKNOWN) while the value has not arrived or is damaged: see text.js readCaptures.
    readonly property var captures: Privacy.readCaptures(capture.known, capture.text)

    property var holders: ({})
    property var recent: ({})
    property double now: Date.now()
    onCapturesChanged: {
        root.now = Date.now()
        var t = Privacy.track(root.holders, root.captures, root.recent, root.now)
        root.holders = t.holders
        root.recent = t.recent
    }
    // Only while a device was just used: one tick at the end of its 15 seconds. No timer runs otherwise.
    Timer {
        id: expiry
        running: Object.keys(root.recent).length > 0
        interval: 1000
        repeat: true
        onTriggered: {
            root.now = Date.now()
            var t = Privacy.track(root.holders, root.captures, root.recent, root.now)
            root.recent = t.recent
        }
    }

    fullRepresentation: DotFrame {
        cols: 2
        rows: 1

        PrivacyTile {
            anchors.fill: parent
            tr: i18n
            trp: i18np
            info: ({ captures: root.captures, nizhod: root.nizhod, recent: root.recent, now: root.now })
        }
    }
}
