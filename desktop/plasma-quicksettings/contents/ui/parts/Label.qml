// The menu's text: whole pixel sizes, one line unless asked otherwise, never read as markup. A name from outside is
// drawn with `clip` on: marks can be piled up on one letter until they reach the row above.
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
    // As Plasma does: the native renderer is only sharp at whole scales. The window's scale, see Hairline.qml.
    readonly property real ratio: Window.window ? Window.window.devicePixelRatio : 1
    renderType: ratio % 1 === 0 ? Text.NativeRendering : Text.QtRendering
}
