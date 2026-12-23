// A hairline: one logical pixel, rounded to whole device pixels.
//
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick

Rectangle {
    required property Theme t
    implicitHeight: 1
    height: Math.max(1, Math.round(Screen.devicePixelRatio)) / Screen.devicePixelRatio
    color: t.sub
}
