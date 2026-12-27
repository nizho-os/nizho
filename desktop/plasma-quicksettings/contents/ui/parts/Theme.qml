// The menu's colours, the same values as nizho-shell-common/src/theme.rs and the approved menu stills
// (design 2026-12-23). `dark` follows the popup's background; the accent is the user's own.
//
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick

QtObject {
    property bool dark: false
    property color accent: "#4db491"       // the user's accent (Accent.qml), for dark looks
    property color accentText: "#1f7a5c"   // the same, darkened until it reads on white

    readonly property color bg: dark ? "#202329" : "#ffffff"
    readonly property color tile: dark ? "#2a2d34" : "#f2f4f7"
    readonly property color sub: dark ? "#33363e" : "#e3e6ea"     // lines
    readonly property color ui: dark ? "#3b3e45" : "#d5dae1"      // the line inside a tile
    readonly property color edge: dark ? "#4a4e57" : "#b9bfc8"    // the menu's own border
    readonly property color hi: dark ? "#f1f1f1" : "#111111"      // text and icons
    readonly property color lo: dark ? "#b0b0b0" : "#5c5c5c"      // second line
    readonly property color off: dark ? "#a0a0a0" : "#6a6a6a"     // missing hardware
    readonly property color ok: dark ? accent : accentText        // on, filled, focused
    readonly property color okInk: dark ? "#07080e" : "#ffffff"
    readonly property color track: dark ? "#4a4e57" : "#c9d0d9"
    readonly property color warn: dark ? "#fbbf5c" : "#b45309"
    readonly property color bad: dark ? "#ff8074" : "#b42318"     // something that did not work
    readonly property color btn: dark ? "#363a42" : "#e9ecf0"
    readonly property color disc: dark ? "#3b3f48" : "#dfe3e9"    // a tile's round icon when off
    readonly property color knob: dark ? "#f1f1f1" : "#ffffff"
    readonly property color knobEdge: dark ? "#f1f1f1" : "#8b929c"
    readonly property color switchOff: dark ? "#747a86" : "#8b929c"
    readonly property color segGround: dark ? tile : btn            // a row of choices and the one picked
    readonly property color segPicked: dark ? "#454a54" : "#ffffff"
}
