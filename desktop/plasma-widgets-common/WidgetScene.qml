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
    readonly property QtObject wallpaper: desktop?.wallpaperGraphicsObject ?? null
    function look(gap) { if (shown && desktop) DesktopState.lookAt(desktopId, wallpaper, Date.now(), gap) }
    onBehindAppChanged: if (behindApp) look()
    onShownChanged: if (shown && behindApp) look()

    // Another wallpaper, or Light and Dark, which bring their own: the old colour is wrong from now on. Looked at when
    // the new picture has faded in, and once more for a large one that loads slowly.
    function renewed() {
        if (!desktop)
            return
        DesktopState.forget(desktopId)
        fadedIn.restart()
        loaded.restart()
    }
    onWallpaperChanged: renewed()
    onDarkChanged: renewed()
    Connections {
        target: scene.wallpaper?.configuration ?? null
        ignoreUnknownSignals: true
        function onValueChanged() { scene.renewed() }
    }
    Timer { id: fadedIn; interval: 900; onTriggered: scene.look(500) }
    Timer { id: loaded; interval: 3000; onTriggered: scene.look(500) }
    // The first look, once the wallpaper has had time to load.
    Timer { interval: 3000; running: scene.desktop !== null; onTriggered: scene.look() }

    readonly property bool windowFocused: Window.active
    onWindowFocusedChanged: DesktopState.desktopFocused = windowFocused
}
