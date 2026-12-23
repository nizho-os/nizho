// One Phosphor icon (MIT, contents/icons/LICENSE), painted in a single colour.
//
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import org.kde.kirigami as Kirigami

Kirigami.Icon {
    property string name
    property int size: 20

    implicitWidth: size
    implicitHeight: size
    width: size
    height: size
    roundToIconSize: false
    isMask: true
    source: name === "" ? "" : Qt.resolvedUrl("../../icons/" + name + ".svg")
}
