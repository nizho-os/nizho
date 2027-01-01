import QtQuick
import QtTest
import org.kde.plasma.workspace.dbus as DBus
import "../../desktop/plasma-quicksettings/contents/ui/backend" as B
import org.kde.plasma.private.volume
import "titles-hidden-cases.js" as Hidden
import "sound-name-cases.js" as SoundNames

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
    B.SoundNames { id: words }
    Component { id: powerC; B.Power {} }
    Component { id: notesC; B.Notes {} }

    Component { id: commandsC; B.Commands {} }
    Component { id: capturesC; B.CaptureList {} }
    Component { id: crestNotesC; B.CrestNotes {} }
    Component { id: mediaC; B.Media {} }

    // The privacy dots as they would be on the bus: there or not, and what they report ("" = no answer).
    function dots(list, there, state, captures) {
        list.watcher.registered = there
        if (!there) return
        var p = {}
        if (state !== "") p.State = state
        if (captures !== "") p.Captures = captures
        list.state.properties = p
    }

    // The same cases as Crest's.
    function test_titles_are_hidden_as_in_crest() {
        verify(Hidden.CASES.length > 10)
        for (var i = 0; i < Hidden.CASES.length; i++) {
            var c = Hidden.CASES[i], list = createTemporaryObject(capturesC, this)
            compare(list.titlesHidden, "off")
            dots(list, c.there, c.state, c.captures)
            tryCompare(list, "titlesHidden", c.why, 1000, JSON.stringify(c))
        }
    }

    function test_titles_stay_hidden_until_the_dots_are_read() {
        var list = createTemporaryObject(capturesC, this)
        dots(list, true, "ok", "[]")
        compare(list.titlesHidden, "unread")
        tryCompare(list, "titlesHidden", "")
        // The dots stop and come back: what they said before no longer counts.
        list.watcher.registered = false
        compare(list.titlesHidden, "off")
        list.watcher.registered = true
        compare(list.titlesHidden, "unread")
        wait(400)
        compare(list.titlesHidden, "unread")
        // A new reading comes as State first, then the list. Nothing is shown in between.
        dots(list, true, "unknown", "[]")
        wait(400)
        dots(list, true, "ok", "[]")
        compare(list.titlesHidden, "unread")
        dots(list, true, "ok", '[{"kind":"screen","name":"OBS"}]')
        tryCompare(list, "titlesHidden", "shared")
        compare(list.captures.length, 1)
        // Sharing starts while a title is shown: gone at once.
        list.calm.interval = 50
        dots(list, true, "ok", "[]")
        tryCompare(list, "titlesHidden", "")
        dots(list, true, "ok", '[{"kind":"screen","name":"OBS"}]')
        compare(list.titlesHidden, "shared")
    }

    // The question "share your screen" records the screen and ends before the share itself is seen.
    function test_titles_stay_hidden_between_the_question_and_the_share() {
        var screen = '[{"kind":"screen"}]', list = createTemporaryObject(capturesC, this), named = 0
        list.calm.interval = 300
        dots(list, true, "ok", "[]")
        tryCompare(list, "titlesHidden", "", 450)    // no share seen: nothing to wait for
        dots(list, true, "ok", screen)
        compare(list.titlesHidden, "shared")
        list.titlesHiddenChanged.connect(function () { if (list.titlesHidden === "") named++ })
        dots(list, true, "ok", "[]")                 // the question was answered
        compare(list.titlesHidden, "shared")
        wait(150)
        dots(list, true, "ok", screen)               // the share is seen
        wait(400)
        dots(list, true, "ok", "[]")                 // the service goes, for longer than the wait, and comes back
        list.watcher.registered = false
        wait(400)
        dots(list, true, "ok", "[]")
        wait(400)
        compare(list.titlesHidden, "shared")
        compare(named, 0)
        tryCompare(list, "titlesHidden", "")
    }

    function test_media_names_nothing_while_hidden() {
        var m = createTemporaryObject(mediaC, this)
        compare(m.title + m.detail, "")    // until it is told that it may
        for (var why of ["shared", "off", "unread"]) {
            m.hiddenWhy = ""
            compare(m.title, "Nila Vellai")
            compare(m.detail, "Elisa, Thendral")
            m.hiddenWhy = why
            compare(m.title + m.detail, "")
            compare(m.present && m.playing && m.canBack && m.canForward && m.canToggle, true)
        }
        m.toggle()
        compare(m.playing, false)
    }

    // An installed app is called by its own name, any other player by the name it gives.
    function test_a_player_is_named_after_its_app() {
        var m = createTemporaryObject(mediaC, this)
        m.hiddenWhy = ""
        function playing(entry, track) {
            var p = m.model.make(2)
            p.identity = "Mozilla org.mozilla.firefox"
            p.desktopEntry = entry
            p.track = track
            m.model.currentPlayer = p
            return m.title + "|" + m.detail
        }
        compare(playing("org.mozilla.firefox", "Nila Vellai"), "Nila Vellai|Firefox, Thendral")
        compare(playing("org.example.long", "Nila Vellai"), "Nila Vellai|Long Player, Thendral")
        compare(playing("org.mozilla.firefox", ""), "Firefox|Thendral")
        compare(playing("not.there", "Nila Vellai"), "Nila Vellai|Mozilla org.mozilla.firefox, Thendral")
        // a path, or nothing: not even looked up
        for (var none of ["", "/usr/share/applications/org.mozilla.firefox", "../org.mozilla.firefox", undefined]) {
            compare(playing(none, "Nila Vellai"), "Nila Vellai|Mozilla org.mozilla.firefox, Thendral")
            compare(m.installed.favorites.length, 0)
        }
        playing("org.mozilla.firefox", "Nila Vellai")
        m.hiddenWhy = "shared"
        compare(m.app + m.title + m.detail, "")
        compare(m.installed.favorites.length, 0)
    }

    // Phone linking is on the Devices page of Settings.
    function test_the_phone_tile_opens_devices() {
        var c = createTemporaryObject(commandsC, this)
        c.openAddress("Devices/phone")
        var asked = Object.keys(c.pending)
        compare(asked.length, 1)
        verify(asked[0].indexOf("NIZHO_SETTINGS_PAGE=Devices/phone nizho-settings-gtk") >= 0, asked[0])
    }

    // Each of these goes to the place where it is done, not only to the program.
    function test_pair_edit_and_hidden_network() {
        function asks(what) {
            var c = createTemporaryObject(commandsC, this)
            what(c)
            compare(Object.keys(c.pending).length, 1)
            return Object.keys(c.pending)[0].split(" # ")[0].replace(c.shellRun, "")
        }
        var id = "0f1e2d3c-4b5a-6978-8796-a5b4c3d2e10f"
        compare(asks(c => c.pairDevice()), "app org.nizho.bluetooth")
        compare(asks(c => c.openAddress("Wi-Fi/hidden")), "cmd env NIZHO_SETTINGS_PAGE=Wi-Fi/hidden nizho-settings-gtk")
        compare(asks(c => c.editConnection(id)), "cmd kcmshell6 kcm_networkmanagement --args Uuid=" + id)
        for (var bad of ["", id + ";id", "$(id)", id.toUpperCase() + "\n", "x" + id, id + "\nid"])
            compare(asks(c => c.editConnection(bad)), "app org.nizho.wifi", bad)
    }

    function test_network() {
        var n = createTemporaryObject(networkC, this)
        compare(n.hasWifi, true)
        compare(n.wifiOn, true)
        tryCompare(n, "wifiName", "Home-5G")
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

    // A sink or source as KDE's volume module has it, from one line of the table.
    function soundDevice(d) {
        var types = { speaker: Port.Speaker, headphones: Port.Headphones, mic: Port.Mic, hdmi: Port.HDMI, line: Port.Line }
        var there = { yes: Port.Available, no: Port.Unavailable, unknown: 0 }
        return { name: d.node, description: d.full, formFactor: "", volume: 0, muted: false, "default": d["default"] === true, pulseProperties: { "device.bus": d.bus }, activePortIndex: 0,
                 ports: d.ports.map(function (p) { return { type: types[p[0]], description: p[1], availability: there[p[2]] } }) }
    }

    // The same names, and the same outputs left out, as in Settings.
    function test_sound_devices_are_called_what_settings_calls_them() {
        verify(SoundNames.CASES.length > 7)
        SoundNames.CASES.forEach(function (c) {
            c.devices.filter(function (d) { return d.bus === "pci" && d.ports.length > 0 }).forEach(function (d) { compare(words.plugged(soundDevice(d)), d.ports[0][2], d.node) })
            var listed = c.devices.map(soundDevice).filter(function (o) { return !words.unplugged(o) })
            compare(words.names(listed), c.devices.map(function (d) { return d.name }).filter(function (n) { return n !== "" }), c.what)
        })
        var s = createTemporaryObject(devicesC, this)
        s.sinks.clear()
        var on = SoundNames.CASES[0].devices.map(soundDevice)
        on.forEach(function (o) { s.sinks.append({ PulseObject: o }) })
        var all = on.map(function (o, i) { return s.object(s.sinks.get(i)) })
        compare(all.map(s.real), [false, true, true, true])
        compare(all.slice(1).map(s.name), ["Screen 2", "Screen 3", "Built-in speakers"])
        compare(all.slice(1).map(s.kind), ["monitor", "monitor", "speaker"])
        s.sinks.clear()
        SoundNames.CASES.find(function (c) { return c.what === "the same port on two cards" }).devices.forEach(function (d) { s.sinks.append({ PulseObject: soundDevice(d) }) })
        compare([0, 1].map(function (i) { return s.name(s.object(s.sinks.get(i))) }), ["Screen (2)", "Screen"])
    }

    // As plain_text does in Settings: a name from a device or an app is one line, read in one direction.
    function test_a_name_from_outside_is_one_line() {
        var usb = { name: "usb", description: "Kural\nUSB\u202e Headset\u0007", pulseProperties: { "device.bus": "usb" }, ports: [] }
        compare(words.name(usb), "KuralUSB Headset")
        compare(words.names([usb]), ["KuralUSB Headset"])
        compare(words.name({ description: "மலர்\u200d", pulseProperties: {}, ports: [] }), "மலர்\u200d")
        var s = createTemporaryObject(devicesC, this)
        compare(s.appName({ client: { name: "Sangam\r\nChat\u200f" }, name: "" }), "SangamChat")
    }

    // The menu's first page names the output in use.
    function test_the_built_in_speakers_have_a_plain_name() {
        var s = createTemporaryObject(soundC, this), sink = PreferredDevice.sink
        PreferredDevice.sink = soundDevice(SoundNames.CASES[0].devices[3])
        compare(s.name, "Built-in speakers")
        PreferredDevice.sink = sink
        compare(s.name, "Speakers")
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
    function test_a_timed_do_not_disturb_ends_by_itself() {
        var at = 1000000000000
        var q = createTemporaryObject(quietC, this, { clock: function () { return at } })
        at += 86400000
        q.settings.notificationsInhibitedUntil = new Date(at + 3600000)
        compare(q.on, true)
        compare(q.forever, false)
        verify(q.expiry.running && q.expiry.interval <= 60000, q.expiry.interval)
        at += 3599950
        q.expiry.triggered()
        compare(q.on, true)
        at += 60
        tryCompare(q, "on", false, 2000)
        verify(!q.expiry.running)
        q.settings.notificationsInhibitedUntil = new Date(at + 3650 * 86400000)
        compare(q.forever, true)
        verify(q.expiry.interval > 86400000 && q.expiry.interval <= 2147483647, q.expiry.interval)
        q.expiry.triggered()
        verify(q.on && q.expiry.running)
    }

    // Crest gets the number and nothing else, when it changes and when Crest starts.
    function test_the_number_for_crest() {
        var sent = function () { var out = DBus.SessionBus.calls.map(function (c) { return [c.service, c.path, c.iface, c.member, c.signature, JSON.stringify(c.arguments)].join(" ") }); DBus.SessionBus.calls = []; return out }
        sent()
        var c = createTemporaryObject(crestNotesC, this)
        c.count = 3
        compare(sent().length, 0, "without Crest nothing is sent")
        c.watcher.registered = true
        compare(sent().join(), "org.nizho.Crest /Crest org.nizho.Crest Notifications (i) [3]")
        c.count = 0
        compare(sent().join(), "org.nizho.Crest /Crest org.nizho.Crest Notifications (i) [0]", "none is told too: the list was cleared or opened")
        c.count = -1
        compare(sent().length, 0, "a number that is not known is not sent")
        c.watcher.registered = false; c.count = 5; compare(sent().length, 0)
        c.watcher.registered = true; compare(sent().length, 1, "Crest was started again")
        var asked = ""; c.wanted.connect(function (o) { asked = o })
        c.clicks.dbusShowNotifications("DP-1"); compare(asked, "DP-1")
    }
}
