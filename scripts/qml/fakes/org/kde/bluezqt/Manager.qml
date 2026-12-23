pragma Singleton
import QtQuick

QtObject {
    id: manager
    property bool bluetoothBlocked: false
    property QtObject adapter: QtObject { property bool powered: true }
    property var adapters: [adapter]
    readonly property var devices: [buds, mouse, phone, keyboard, stranger]
    readonly property var connectedDevices: [buds, mouse].filter(function (d) { return d.connected })
    readonly property bool bluetoothOperational: !bluetoothBlocked && adapter.powered && adapters.length > 0

    // Made-up devices. `type` as in Device.qml.
    component Dev: QtObject {
        property string name
        property int type
        property bool paired: true
        property bool connected: false
        property QtObject battery: null
        property string ubi: "/org/bluez/hci0/dev_00_11_22_33_44_55"
        property var calls: []
        function connectToDevice() { calls.push("connect") }
        function disconnectFromDevice() { calls.push("disconnect") }
    }
    property Dev buds: Dev { name: "Mullai Buds"; type: 5; connected: true; battery: QtObject { property int percentage: 80 } }
    property Dev mouse: Dev { name: "Kurinji Mouse"; type: 8; connected: true; battery: QtObject { property int percentage: 45 } }
    property Dev phone: Dev { name: "Marutham phone"; type: 0 }
    property Dev keyboard: Dev { name: "Neithal Keyboard"; type: 7 }
    property Dev stranger: Dev { name: "Somebody's speaker"; type: 6; paired: false }
}
