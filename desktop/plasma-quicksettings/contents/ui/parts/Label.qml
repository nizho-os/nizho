// The menu's text: whole pixel sizes, one line unless asked otherwise, never read as markup.
//
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick

Text {
    property int px: 14

    font.pixelSize: px
    textFormat: Text.PlainText
    elide: Text.ElideRight
    verticalAlignment: Text.AlignVCenter
    height: implicitHeight
    lineHeightMode: Text.FixedHeight
    lineHeight: px >= 14 ? 20 : 16
    // As Plasma does: the native renderer is only sharp at whole scales.
    renderType: Screen.devicePixelRatio % 1 === 0 ? Text.NativeRendering : Text.QtRendering
}
