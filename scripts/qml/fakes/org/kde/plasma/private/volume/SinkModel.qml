import QtQuick

// The real model hands out its objects as the PulseObject role. `default` is added here: a QML property may
// not be called that.
ListModel {
    id: list
    function add(o, chosen) {
        var wrapped = { name: o.name, description: o.description, formFactor: o.formFactor, "default": chosen }
        list.append({ PulseObject: wrapped })
    }
    Component.onCompleted: {
        add(PreferredDevice.speakers, true)
        add(PreferredDevice.buds, false)
        add(PreferredDevice.monitor, false)
    }
}
