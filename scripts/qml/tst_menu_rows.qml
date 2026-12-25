import QtQuick
import QtTest
import "../../desktop/plasma-quicksettings/contents/ui" as M
import "../../desktop/plasma-quicksettings/contents/ui/parts" as P
import "../../desktop/plasma-quicksettings/contents/ui/backend" as B

// The rows that are there only when needed: drive, printing, music, keyboard.
TestCase {
    id: test
    name: "MenuRows"
    when: windowShown
    width: 460
    height: 900
    visible: true

    function i18n(text) {
        for (var i = 1; i < arguments.length; i++) text = text.replace("%" + i, arguments[i])
        return text
    }

    P.Theme { id: light }
    Component { id: drivesC; B.Drives {} }
    Component { id: printingC; B.Printing {} }
    Component { id: mediaC; B.Media {} }
    Component { id: keysC; B.Layouts {} }
    Component { id: screenKeysC; QtObject { property bool needed: true } }
    Component { id: menuC; M.Menu { t: light; animate: false } }
    Component { id: spyC; SignalSpy {} }

    function walk(item, visit) {
        for (var i = 0; i < item.children.length; i++) {
            var c = item.children[i]
            if (!c.visible) continue
            visit(c)
            walk(c, visit)
        }
    }
    function all(item, name) {
        var found = []
        walk(item, function (c) { if (c.objectName === name) found.push(c) })
        return found
    }
    function one(item, name) {
        var found = all(item, name)
        compare(found.length, 1, name)
        return found[0]
    }
    function everything(maxHeight) {
        var keys = createTemporaryObject(keysC, test)
        keys.keyboard.layoutsList = [{ shortName: "us", displayName: "", longName: "English" }, { shortName: "ta", displayName: "", longName: "Tamil" }]
        var menu = createTemporaryObject(menuC, test, { maxHeight: maxHeight, drives: createTemporaryObject(drivesC, test),
            printing: createTemporaryObject(printingC, test), media: createTemporaryObject(mediaC, test), keys: keys,
            screenKeys: createTemporaryObject(screenKeysC, test) })
        wait(50)
        return menu
    }

    function everythingReadable(row) {
        wait(30)
        var texts = 0
        walk(row, function (c) { if (c.text !== undefined && c.truncated !== undefined && c.text !== "") { texts++; verify(!c.truncated, c.text) } })
        compare(texts, 2)
    }

    function test_nothing_in_use_takes_no_room() {
        var menu = createTemporaryObject(menuC, test)
        wait(30)
        compare(menu.implicitHeight, 383)
        compare(all(menu, "drive").length + all(menu, "media").length + all(menu, "print").length, 0)
    }

    function test_drive() {
        var menu = everything(10000), row = one(menu, "drive")
        compare(row.title, "KAVI-32GB")
        compare(row.detail, "Removable drive, 11 GB free")
        var open = one(row, "open"), eject = one(row, "eject")
        compare(eject.mapToItem(row, 0, 0).x - (open.mapToItem(row, 0, 0).x + open.width), 8)
        var spy = createTemporaryObject(spyC, test, { target: menu.drives, signalName: "openFolder" })
        mouseClick(one(row, "open"))
        compare(spy.signalArguments[0][0], "/run/media/kavi/KAVI-32GB")
        mouseClick(one(row, "eject"))
        compare(menu.drives.ejecting, "udi/1")
    }

    // The engine also lists the computer's own partitions: those never get an Eject button.
    function test_own_disk_is_not_a_removable_drive() {
        var drives = createTemporaryObject(drivesC, test)
        compare(drives.list.map(function (d) { return d.name }), ["KAVI-32GB"])
        // Either mark is enough.
        var usb = { "Device Types": ["Storage Access"], "Removable": false, "Hotpluggable": true }
        verify(drives.takesOut(usb))
        verify(!drives.takesOut({ "Device Types": ["Storage Access"], "Removable": false, "Hotpluggable": false }))
        verify(!drives.takesOut({ "Device Types": ["Storage Access"] }))
        verify(!drives.takesOut({ "Device Types": ["Storage Drive"], "Removable": true }))
        verify(!drives.takesOut(undefined))
        // Nizho started from a USB disk: its own parts are marked removable too, but stay out of the menu.
        var paths = ["/", "/boot", "/boot/efi", "/sysroot", "/etc", "/var", "/home", "/var/home"]
        for (var i = 0; i < paths.length; i++) verify(!drives.takesOut(Object.assign({ "File Path": paths[i] }, usb)), paths[i])
        verify(drives.takesOut(Object.assign({ "File Path": "/run/media/kavi/boot" }, usb)))
        verify(drives.takesOut(Object.assign({ "File Path": "/var/mnt/films" }, usb)))
    }

    function test_printing_and_music() {
        var menu = everything(10000), print = one(menu, "print")
        compare(print.title, "Printing Letter.pdf")
        compare(print.detail, "1 document in the queue")
        var spy = createTemporaryObject(spyC, test, { target: menu, signalName: "requested" })
        mouseClick(print)
        compare(spy.signalArguments[0][0], "printers")

        var media = one(menu, "media")
        compare(media.title, "Title hidden")
        compare(media.detail, "Can't tell if the screen is shared")
        everythingReadable(media)
        menu.media.hiddenWhy = "shared"
        compare(media.title, "Title hidden")
        compare(media.detail, "The screen is shared or recorded")
        everythingReadable(media)
        verify(one(media, "previous").enabled && one(media, "playPause").enabled && one(media, "next").enabled)
        menu.media.hiddenWhy = ""
        compare(media.title, "Nila Vellai")
        compare(media.detail, "Elisa, Thendral")
        mouseClick(one(media, "previous"))
        mouseClick(one(media, "next"))
        compare(menu.media.model.pressed, ["previous", "next"])
        mouseClick(one(media, "playPause"))
        compare(menu.media.playing, false)
        verify(all(menu, "media").length === 1)
        menu.media.model.currentPlayer = menu.media.model.make(1)
        compare(all(menu, "media").length, 0)
    }

    function test_keyboard() {
        var menu = everything(10000), seg = one(menu, "layouts")
        compare(seg.options.map(function (o) { return o.label }), ["English", "Tamil"])
        mouseClick(seg, seg.width - 20, 20)
        compare(menu.keys.at, 1)
        var spy = createTemporaryObject(spyC, test, { target: menu, signalName: "requested" })
        mouseClick(one(menu, "screenKeyboard"))
        compare(spy.signalArguments[0][0], "screenkeyboard")
    }

    function test_they_scroll_when_the_screen_is_short() {
        var tall = everything(10000)
        var full = tall.implicitHeight
        verify(full > 600, full)
        compare(one(tall, "rows").interactive, false)
        var menu = everything(560)
        compare(menu.implicitHeight, 560)
        verify(one(menu, "rows").interactive)
    }
}
