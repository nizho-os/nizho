// What every Nizho desktop widget asks about its place: light or dark (the colour scheme), whether an app is in
// front of the desktop, the wallpaper's colour, and whether anyone can see the widget.
//
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import org.kde.kirigami as Kirigami

Item {
    id: scene

    readonly property bool dark: Kirigami.ColorUtils.brightnessForColor(Kirigami.Theme.backgroundColor) === Kirigami.ColorUtils.Dark
    readonly property bool behindApp: DesktopState.appInFront
    // False while the screen is locked or one window covers this widget's screen: nobody can see it.
    readonly property bool shown: DesktopState.showing(Screen.virtualX, Screen.virtualY)

    // The desktop the widget is on (Plasmoid.containment), and its wallpaper's main colour ("" until it is known).
    property QtObject desktop
    readonly property int desktopId: desktop && desktop.id !== undefined ? desktop.id : -1
    readonly property string wallpaperColour: DesktopState.wallpaperColours[desktopId] || ""
    function look() { if (shown && desktop) DesktopState.lookAt(desktopId, desktop.wallpaperGraphicsObject, Date.now()) }
    onBehindAppChanged: if (behindApp) look()
    // The first look, once the wallpaper has had time to load.
    Timer { interval: 3000; running: scene.desktop !== null; onTriggered: scene.look() }

    readonly property bool windowFocused: Window.active
    onWindowFocusedChanged: DesktopState.desktopFocused = windowFocused
}
