// Plasma's clipboard history (Klipper). It runs only while something holds a KlipperInterface, so the menu
// holds one from the moment the bar is up: copies are kept and Meta+V has a list to show even without KDE's
// clipboard icon in the tray.
//
// plasma-api: org.kde.plasma.private.clipboard KlipperInterface configure
// plasma-api: org.kde.plasma.private.clipboard HistoryModel moveToTop
// plasma-api: org.kde.plasma.workspace.dbus SessionBus asyncCall
// plasma-api-strings: org.kde.plasma.private.clipboard uuid type imageSize display
// plasma-api: org.kde.kquickcontrolsaddons Clipboard formats
//
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import org.kde.plasma.private.clipboard
import org.kde.plasma.workspace.dbus as DBus
import org.kde.kquickcontrolsaddons as Addons

QtObject {
    id: clips

    property QtObject klipper: KlipperInterface {}
    property QtObject model: HistoryModel {}
    // What is on the clipboard: only the kinds it is offered as are read, never what it holds.
    property QtObject selection: Addons.Clipboard {}

    // What a row's `model` holds. Klipper's kinds: 2 text, 4 picture, 8 files and addresses.
    function isPicture(model) { return model.type === 4 }
    function size(model) { return model.imageSize }
    // Only the start of it, on one line: an entry can be very long.
    function text(model) { return String(model.display || "").slice(0, 200).replace(/\s+/g, " ").trim() }
    function id(model) { return model.uuid }
    // Whether the history's first entry, of this kind, can be what is on the clipboard. It is not after a
    // password, which the history leaves out, or after a picture it does not keep.
    function holds(type) {
        var kinds = Array.from(selection.formats || [])
        if (kinds.some(function (k) { return k.toLowerCase() === "x-kde-passwordmanagerhint" })) return false
        return kinds.some(function (k) {
            return type === 4 ? k.indexOf("image/") === 0 : k.indexOf("text/plain") === 0 || k === "text/uri-list"
        })
    }
    // Puts an older entry back on the clipboard.
    function use(uuid) { model.moveToTop(uuid) }
    // The page has asked already. The model's own clearHistory() asks again in a window; the menu closes behind that
    // window while the click is still being handled, and Plasma's shell goes down with it (seen 30 Dec 2026).
    function clear() {
        DBus.SessionBus.asyncCall({ service: "org.kde.klipper", path: "/klipper", iface: "org.kde.klipper.klipper",
                                    member: "clearClipboardHistory", arguments: [], signature: "" })
    }
    function configure() { klipper.configure() }
}
