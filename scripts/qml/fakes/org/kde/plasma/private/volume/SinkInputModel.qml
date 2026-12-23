import QtQuick

ListModel {
    Component.onCompleted: {
        var stream = function (app, volume, virtual) {
            return { PulseObject: { name: "stream", client: { name: app }, iconName: "audio-x-generic", volume: volume,
                                    muted: false, virtualStream: virtual, hasVolume: true, volumeWritable: true } }
        }
        append(stream("Elisa", 32768, false))
        append(stream("Dragon Player", 65536, false))
        append(stream("loopback", 65536, true))
    }
}
