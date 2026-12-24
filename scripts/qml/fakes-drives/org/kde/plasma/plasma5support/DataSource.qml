// Stand-in for Plasma's device engines, for tests: a made-up stick, and two partitions of the computer's own
// disk, which the hotplug engine lists too (seen in a VM on Plasma 6.8.4). Apart from the other stand-ins,
// since the desktop itself uses the real module.
import QtQuick

QtObject {
    id: source
    property string engine
    property var connectedSources: []
    property var sources: engine === "hotplug" ? ["udi/boot", "udi/1", "udi/root"] : []
    property var data: engine !== "soliddevice" ? ({}) : ({ "udi/1": { "Device Types": ["Block", "Storage Volume", "Storage Access"],
        "Removable": true, "Hotpluggable": true, "Description": "KAVI-32GB", "Accessible": true, "File Path": "/run/media/kavi/KAVI-32GB", "Free Space": 11500000000 },
        "udi/boot": { "Device Types": ["Block", "Storage Access", "Storage Volume"], "Removable": false, "Hotpluggable": false,
            "Description": "nizho-boot", "Accessible": true, "File Path": "/boot", "Free Space": 700000000 },
        "udi/root": { "Device Types": ["Block", "Storage Access", "Storage Volume"], "Removable": false, "Hotpluggable": false,
            "Parent UDI": "/", "Description": "nizho-root", "Accessible": true, "File Path": "/sysroot", "Free Space": 40000000000 } })
    property var asked: []
    signal newData(string source, var data)
    signal sourceRemoved(string source)
    // Commands are only remembered, as in the stand-in under fakes: with both folders given, this one is used.
    function connectSource(name) { source.asked = source.asked.concat(name) }
    function disconnectSource(name) {}
    function serviceForSource(udi) {
        return { operationDescription: function (what) { return what },
                 startOperationCall: function (what) { source.asked = source.asked.concat(what + " " + udi) } }
    }
}
