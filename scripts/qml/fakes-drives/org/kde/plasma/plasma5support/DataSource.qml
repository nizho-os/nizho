// Stand-in for Plasma's device engines, for tests: one made-up removable drive. Apart from the other
// stand-ins, since the desktop itself uses the real module.
import QtQuick

QtObject {
    id: source
    property string engine
    property var connectedSources: []
    property var sources: engine === "hotplug" ? ["udi/1"] : []
    property var data: engine !== "soliddevice" ? ({}) : ({ "udi/1": { "Device Types": ["Block", "Storage Volume", "Storage Access"],
        "Description": "KAVI-32GB", "Accessible": true, "File Path": "/run/media/kavi/KAVI-32GB", "Free Space": 11500000000 } })
    property var asked: []
    signal newData(string source, var data)
    signal sourceRemoved(string source)
    function serviceForSource(udi) {
        return { operationDescription: function (what) { return what },
                 startOperationCall: function (what) { source.asked = source.asked.concat(what + " " + udi) } }
    }
}
