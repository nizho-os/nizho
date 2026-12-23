import QtQuick
import QtTest
import "../../desktop/plasma-quicksettings/contents/ui/backend" as B

// The menu's adapters against stand-ins for Plasma's modules (scripts/qml/fakes, made-up values): what each one
// reads and what it asks the system to do. That the real modules have these names is
// scripts/check-plasma-api.py's job, run while the image is built.
TestCase {
    name: "MenuBackend"

    Component { id: networkC; B.Network {} }
    Component { id: bluetoothC; B.Bluetooth {} }
    Component { id: soundC; B.Sound {} }
    Component { id: brightnessC; B.Brightness {} }
    Component { id: batteryC; B.Battery {} }
    Component { id: capsC; B.CapsLock {} }
    Component { id: layoutsC; B.Layouts {} }
    Component { id: quietC; B.Quiet {} }
    Component { id: devicesC; B.SoundDevices {} }
    Component { id: powerC; B.Power {} }
    Component { id: notesC; B.Notes {} }

    Component { id: commandsC; B.Commands {} }

    // Phone linking is on the Devices page of Settings.
    function test_the_phone_tile_opens_devices() {
        var c = createTemporaryObject(commandsC, this)
        c.openAddress("Devices/phone")
        var asked = Object.keys(c.pending)
        compare(asked.length, 1)
        verify(asked[0].indexOf("NIZHO_SETTINGS_PAGE=Devices/phone nizho-settings-gtk") >= 0, asked[0])
    }

    function test_network() {
        var n = createTemporaryObject(networkC, this)
        compare(n.hasWifi, true)
        compare(n.wifiOn, true)
        tryCompare(n, "wifiName", "Kaveri-5G")
        compare(n.strength, 82)
        compare(n.wired, false)
        n.setWifi(false)
        compare(n.handler.calls.length, 1)
        compare(n.handler.calls[0], false)
        n.list.model.setProperty(0, "ConnectionState", 0)
        compare(n.wifiName, "")
        n.list.model.append({ ConnectionState: 2, Type: 13, ItemUniqueName: "Wired connection 1", Signal: 0 })
        compare(n.wired, true)
        compare(n.wifiName, "")
        n.enabled.wirelessHwEnabled = false
        compare(n.canSwitch, false)
    }

    function test_bluetooth() {
        var b = createTemporaryObject(bluetoothC, this)
        compare(b.hasAdapter, true)
        compare(b.on, true)
        compare(b.deviceName, "Mullai Buds")
        b.setOn(false)
        compare(b.on, false)
        b.setOn(true)
        compare(b.on, true)
    }

    function test_sound() {
        var s = createTemporaryObject(soundC, this)
        compare(s.hasOutput, true)
        compare(s.percent, 64)
        compare(s.name, "Speakers")
        s.toggleMute()
        compare(s.muted, true)
        s.setPercent(50)
        compare(s.sink.volume, 32768)
        compare(s.muted, false)
        var keep = s.sink.name
        s.sink.name = "auto_null"
        compare(s.hasOutput, false)
        compare(s.percent, -1)
        s.sink.name = keep
    }

    // Kirigami.Icon loads an address it is given, so what an app sends is used only as a theme name.
    function test_an_app_never_names_an_address_as_its_icon_data() {
        return [{ tag: "address", sent: "http://example.invalid/x.png?q=1", used: "" },
                { tag: "https", sent: "https://example.invalid/x", used: "" },
                { tag: "file address", sent: "file:///etc/hostname", used: "" },
                { tag: "path", sent: "/usr/share/pixmaps/x.png", used: "" },
                { tag: "theme name", sent: "org.kde.elisa-symbolic", used: "org.kde.elisa-symbolic" }]
    }
    function test_an_app_never_names_an_address_as_its_icon(row) {
        compare(createTemporaryObject(devicesC, this).appIcon({ iconName: row.sent }), row.used)
        compare(createTemporaryObject(notesC, this).icon({ applicationIconName: row.sent }), row.used)
        var p = createTemporaryObject(powerC, this)
        p.awake.requestedInhibitions = [{ appName: row.sent, prettyName: "Player", reason: "r", allowed: true }]
        compare(p.holders[0].icon, row.used)
        compare(p.holders[0].id, row.sent)       // still what "Let it sleep" sends back
    }

    function test_volume_above_100_is_shown_as_it_is() {
        var s = createTemporaryObject(soundC, this)
        var before = s.sink.volume
        s.sink.volume = 85197                     // 130 %
        compare(s.percent, 130)
        s.sink.volume = before
    }

    function test_brightness_prefers_the_built_in_screen() {
        var b = createTemporaryObject(brightnessC, this)
        tryCompare(b, "percent", 55)
        compare(b.internal, true)
        compare(b.name, "")
        b.setPercent(80)
        compare(b.control.calls[0][0], "display0")
        compare(b.control.calls[0][1], 160)
        b.list.model.remove(1)
        compare(b.internal, false)
        compare(b.name, "Thamarai 27")
        compare(b.percent, 30)
        b.list.model.remove(0)
        compare(b.percent, -1)
    }

    function test_battery() {
        var b = createTemporaryObject(batteryC, this)
        compare(b.present, true)
        compare(b.percent, 72)
        compare(b.charging, false)
        compare(b.remaining, 11400000)
        b.model.state = 1
        compare(b.charging, true)
    }

    function test_caps_lock_and_layouts() {
        var c = createTemporaryObject(capsC, this)
        compare(c.state.key, Qt.Key_CapsLock)
        compare(c.on, false)
        c.state.locked = true
        compare(c.on, true)
        var l = createTemporaryObject(layoutsC, this)
        compare(l.code, "")           // one layout: nothing to show
        l.keyboard.layoutsList = [{ shortName: "us" }, { shortName: "ta" }]
        l.keyboard.layout = 1
        compare(l.code, "TA")
    }

    function test_do_not_disturb() {
        var q = createTemporaryObject(quietC, this)
        compare(q.on, false)
        q.toggle()
        compare(q.on, true)
        verify(q.settings.notificationsInhibitedUntil > new Date())
        q.toggle()
        compare(q.on, false)
        compare(q.settings.saves, 2)
        q.settings.notificationsInhibitedByApplication = true
        compare(q.on, true)
    }
}
