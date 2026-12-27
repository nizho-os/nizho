// The time zones the system knows (tzdata), for the settings of the world clock. Nothing is looked up online.
//
// plasma-api: org.kde.plasma.workspace.timezoneselector TimeZoneUtils availableTimeZoneIds
//
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import org.kde.plasma.workspace.timezoneselector

QtObject {
    readonly property var ids: Array.from(TimeZoneUtils.availableTimeZoneIds()).map(String)
}
