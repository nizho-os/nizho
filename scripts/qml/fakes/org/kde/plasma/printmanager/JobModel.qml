// Stand-in for KDE's print jobs, for tests: one made-up job being printed.
import QtQuick

ListModel {
    enum Which { WhichAll, WhichActive, WhichCompleted }
    property int jobFilter: 0
    Component.onCompleted: append({ jobName: "Letter.pdf", jobState: 5 })
}
