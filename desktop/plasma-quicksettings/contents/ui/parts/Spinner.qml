// Something is on its way. It stands still when animations are off.
//
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import org.kde.kirigami as Kirigami

Icon {
    id: spinner
    name: "circle-notch"
    size: 18
    RotationAnimator on rotation { running: spinner.visible && Kirigami.Units.longDuration > 0; from: 0; to: 360; duration: 1000; loops: Animation.Infinite }
}
