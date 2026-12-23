import QtQuick

ListModel {
    Component.onCompleted: append({ PulseObject: { name: "alsa_input.analog", description: "Laptop microphone", "default": true } })
}
