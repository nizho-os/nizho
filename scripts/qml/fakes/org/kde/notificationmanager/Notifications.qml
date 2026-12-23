// Stand-in for Plasma's notification history, for tests: made-up notifications.
import QtQuick

ListModel {
    id: model
    enum Values { LowUrgency = 1, NormalUrgency = 2, CriticalUrgency = 4, SortByDate = 0, GroupDisabled = 0, ClearExpired = 2 }

    property int limit: 0
    property bool showExpired: false
    property bool showDismissed: false
    property bool showJobs: true
    property int urgencies: 0
    property int sortMode: 0
    property int groupMode: 0
    property var lastRead: null
    property int unreadNotificationsCount: 2
    property int invoked: -1
    property int cleared: 0

    onLastReadChanged: unreadNotificationsCount = 0
    function index(row, column) { return row }
    function invokeDefaultAction(row) { invoked = row }
    function clear(flags) { cleared = flags; remove(0, count) }

    Component.onCompleted: {
        append({ summary: "Screenshot saved", applicationName: "Spectacle", applicationIconName: "",
                 created: new Date(2026, 0, 1, 18, 12), updated: new Date(2026, 0, 1, 18, 12), hasDefaultAction: true })
        append({ summary: "<img src=\"http://example.invalid/x\">\nsecond line", applicationName: "Printing",
                 applicationIconName: "http://example.invalid/icon.png",
                 created: new Date(2026, 0, 1, 17, 40), updated: new Date(2026, 0, 1, 17, 40), hasDefaultAction: false })
    }
}
