// Removable drives: Plasma's device engines, the ones its Disks & Devices list was built on. Eject
// unmounts the volume, which writes out what is still waiting, and then ejects or powers off the drive
// unless another part of it is in use.
//
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import org.kde.plasma.plasma5support as P5Support

Item {
    id: drives
    visible: false
    width: 0
    height: 0

    property var list: []                   // [{ udi, name, open, path, free }]
    property string opening: ""             // mounted because Open was pressed: show it when it is ready
    property var stuck: ({})                // udi -> Eject was pressed and it is still mounted
    property string ejecting: ""

    signal openFolder(string path)

    // The hotplug engine lists the computer's own partitions too. Only drives that can be taken out belong here
    // (Plasma sets Removable on a volume for sticks, cards and USB disks). Not known counts as no.
    function takesOut(d) {
        return !!d && !!d["Device Types"] && d["Device Types"].indexOf("Storage Access") >= 0
            && (d["Removable"] === true || d["Hotpluggable"] === true) && !holdsSystem(String(d["File Path"] || ""))
    }
    // Nizho can run from a USB disk itself: what the system is mounted from is not offered either.
    function holdsSystem(path) {
        return ["/", "/var", "/home", "/var/home"].indexOf(path) >= 0 || /^\/(boot|sysroot|etc|usr)(\/|$)/.test(path)
    }
    function refresh() {
        var out = []
        var udis = hotplug.sources
        for (var i = 0; i < udis.length; i++) {
            var d = solid.data[udis[i]]
            if (!takesOut(d)) continue
            out.push({ udi: udis[i], name: String(d["Description"] || ""), open: !!d["Accessible"],
                       path: String(d["File Path"] || ""), free: Number(d["Free Space"] || 0) })
        }
        list = out
        for (var j = 0; j < out.length; j++) {
            if (out[j].udi === opening && out[j].open && out[j].path !== "") {
                opening = ""
                openFolder(out[j].path)
            }
        }
    }
    function operate(udi, what) {
        var service = solid.serviceForSource(udi)
        service.startOperationCall(service.operationDescription(what))
    }
    function open(drive) {
        if (drive.open) { openFolder(drive.path); return }
        opening = drive.udi
        operate(drive.udi, "mount")
    }
    function eject(udi) {
        var s = Object.assign({}, stuck); delete s[udi]; stuck = s
        ejecting = udi
        operate(udi, "unmount")
        waited.restart()
    }
    Timer {
        id: waited
        interval: 8000
        onTriggered: {
            for (var i = 0; i < drives.list.length; i++) {
                if (drives.list[i].udi !== drives.ejecting || !drives.list[i].open) continue
                var s = Object.assign({}, drives.stuck); s[drives.ejecting] = true; drives.stuck = s
            }
        }
    }

    P5Support.DataSource {
        id: hotplug
        engine: "hotplug"
        connectedSources: sources
        onSourcesChanged: drives.refresh()
    }
    P5Support.DataSource {
        id: solid
        engine: "soliddevice"
        connectedSources: hotplug.sources
        onNewData: drives.refresh()
        onSourceRemoved: drives.refresh()
    }
    Component.onCompleted: refresh()
}
