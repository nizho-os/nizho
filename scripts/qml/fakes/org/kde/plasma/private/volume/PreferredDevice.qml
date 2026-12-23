pragma Singleton
import QtQuick

// Made-up devices and streams.
QtObject {
    id: preferred
    component Dev: QtObject {
        property string name
        property string description
        property string formFactor
        property string iconName
        property int volume: 41943        // 64 %
        property bool muted: false
        property bool isDefault: false
    }
    property Dev speakers: Dev { name: "alsa_output.analog"; description: "Speakers" }
    property Dev buds: Dev { name: "bluez_output.buds"; description: "Mullai Buds"; formFactor: "headphone" }
    property Dev monitor: Dev { name: "alsa_output.hdmi"; description: "Thamarai 27 monitor" }
    property Dev mic: Dev { name: "alsa_input.analog"; description: "Laptop microphone"; volume: 52429 }
    property var sink: speakers
    property var source: mic
}
