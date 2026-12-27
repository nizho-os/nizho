/*
    Switches to a desktop. Plasma's VirtualDesktopInfo only tells which desktop is current; its requestActivate
    is not callable from QML, so KWin is asked directly.

    SPDX-License-Identifier: GPL-3.0-or-later
*/

import QtQml
import org.kde.plasma.workspace.dbus as DBus

QtObject {
    // `index` counts from 0, KWin from 1.
    function to(index) {
        DBus.SessionBus.asyncCall({ service: "org.kde.KWin", path: "/KWin", iface: "org.kde.KWin",
                                    member: "setCurrentDesktop", arguments: [index + 1], signature: "(i)" })
    }
}
