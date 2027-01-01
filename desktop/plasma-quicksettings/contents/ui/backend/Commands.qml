// Every program the menu starts, each a fixed text: nothing a network, device or app names is ever put
// into a command. All of them go through nizho-shell-run (system/nizho-shell-run): apps get a systemd unit
// of their own and print nothing back, short commands are time-limited and their output capped.
//
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import org.kde.plasma.plasma5support as P5Support

Item {
    id: commands
    visible: false
    width: 0
    height: 0

    readonly property string shellRun: "/usr/libexec/nizho-shell-run "
    property var pending: ({})
    property var clips: null               // backend/Clipboard.qml, which opens Klipper's settings

    P5Support.DataSource {
        id: exec
        engine: "executable"
        onNewData: (source, data) => {
            var cb = commands.pending[source]
            delete commands.pending[source]
            disconnectSource(source)
            if (cb) cb(data["exit code"], String(data["stdout"] || ""))
        }
    }

    // args is what nizho-shell-run gets: "read <seconds> <command>", "app <desktop-id>" or "cmd <program>".
    function run(args, cb) {
        // A unique tail keeps two identical commands from sharing one source.
        var tail = " # " + Date.now() + Math.random()
        pending[shellRun + args + tail] = cb
        exec.connectSource(shellRun + args + tail)
    }

    // The state file the phone-link helper writes. Anyone can read it; asking firewalld instead needs an
    // administrator password, and opening this panel must never ask for one (VM test, 12 November 2026).
    function readPhoneLink(done) { run("read 2 cat /etc/nizho/phone-link", done) }

    // A page of Settings by its address (NIZHO-SETTINGS-B-PLAN, "Decisions"). Until Settings takes these,
    // each opens what exists today. This is the only place to change then.
    function openAddress(address) {
        switch (address) {
        case "Wi-Fi": openWifi(); break
        // Joining by name is a row of the Wi-Fi page. Settings opens the page for every address below it.
        case "Wi-Fi/hidden": run("cmd env NIZHO_SETTINGS_PAGE=Wi-Fi/hidden nizho-settings-gtk"); break
        case "Bluetooth": openBluetooth(); break
        case "Sound": openSound(); break
        case "Devices/phone": openPhone(); break
        case "Battery": openBattery(); break
        case "Display": openDisplay(); break
        case "Notifications": openNotifications(); break
        case "Clipboard": if (clips) clips.configure(); break
        default: openSettings()
        }
    }

    function openSettings() { run("app org.nizho.settings") }
    function openPhone() { run("cmd env NIZHO_SETTINGS_PAGE=Devices/phone nizho-settings-gtk") }
    function openDisplay() { run("cmd env NIZHO_SETTINGS_PAGE=Devices nizho-settings-gtk") }
    function openBattery() { run("cmd env NIZHO_SETTINGS_PAGE=Battery nizho-settings-gtk") }
    function openWifi() { run("app org.nizho.wifi") }
    function openBluetooth() { run("app org.nizho.bluetooth") }
    // Settings looks for new devices as soon as its Bluetooth page shows.
    function pairDevice() { openBluetooth() }
    // One saved connection, by NetworkManager's own number for it, in the window Settings opens for the same.
    function editConnection(uuid) {
        if (/^[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$/.test(uuid)) run("cmd kcmshell6 kcm_networkmanagement --args Uuid=" + uuid)
        else openWifi()
    }
    // ubi is BlueZ's own object path, checked against its form before it gets here; checked again here.
    function sendFile(ubi) {
        if (/^\/org\/bluez\/hci[0-9]+\/dev_[0-9A-F_]+$/.test(ubi)) run("cmd bluedevil-sendfile -u " + ubi)
    }
    function openSound() { run("app org.nizho.sound") }
    function openPermissions() { run("app org.nizho.perms") }
    function openNotifications() { run("cmd kcmshell6 kcm_notifications") }
    // KDE's own chooser for a second screen: extend, mirror, one screen only.
    function chooseScreens() { run("read 5 busctl --user call org.kde.kscreen.osdService /org/kde/kscreen/osdService org.kde.kscreen.osdService showActionSelector") }
    function openPrinters() { run("cmd kcmshell6 kcm_printer_manager") }
    // A mounted drive's folder, handed to the file manager as an address: no command line sees its name.
    function openFolder(path) {
        if (path.charAt(0) === "/") Qt.openUrlExternally("file://" + path.split("/").map(encodeURIComponent).join("/"))
    }
    function showScreenKeyboard() { run("read 3 busctl --user call org.kde.KWin /VirtualKeyboard org.kde.kwin.VirtualKeyboard forceActivate") }
    // Outside Plasma's own unit: the switch starts Plasma again.
    function switchLook(name) {
        if (name === "light") run("cmd /usr/libexec/nizho-look-button light")
        else if (name === "dark") run("cmd /usr/libexec/nizho-look-button dark")
    }
    function lock() { run("read 5 loginctl lock-session") }
    function leave() { run("read 5 busctl --user call org.kde.LogoutPrompt /LogoutPrompt org.kde.LogoutPrompt promptAll") }
}
