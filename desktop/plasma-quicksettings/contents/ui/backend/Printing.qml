// Print jobs that are not finished, from CUPS through KDE's print manager.
//
// plasma-api: org.kde.plasma.printmanager JobModel jobFilter WhichActive
// plasma-api: org.kde.plasma.printmanager JobSortFilterModel sourceModel activeCount
// plasma-api-strings: org.kde.plasma.printmanager jobName jobState
// plasma-api-lib: org.kde.plasma.printmanager libkcups.so
//
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import QtQml.Models
import org.kde.plasma.printmanager as PM

QtObject {
    id: printing

    property QtObject jobs: PM.JobModel { jobFilter: PM.JobModel.WhichActive }
    property QtObject active: PM.JobSortFilterModel { sourceModel: printing.jobs }
    readonly property int count: active.activeCount
    // The first job: its name, and whether the printer is working on it (IPP job state 5).
    property string name: ""
    property bool busy: false
    property QtObject first: Instantiator {
        model: printing.active
        delegate: QtObject {
            required property int index
            required property string jobName
            required property int jobState
            readonly property bool top: index === 0
            readonly property var now: [jobName, jobState]
            function take() { if (top) { printing.name = jobName; printing.busy = jobState === 5 } }
            onNowChanged: take()
            onTopChanged: take()
            Component.onCompleted: take()
        }
    }
}
