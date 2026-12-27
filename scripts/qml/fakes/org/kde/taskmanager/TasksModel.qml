import QtQuick

// The windows of the desktop, none until a test appends one: IsActive, IsMaximized, IsFullScreen, ScreenGeometry.
ListModel {
    enum GroupMode { GroupDisabled }
    enum SortMode { SortDisabled }
    dynamicRoles: true
    property int groupMode
    property int sortMode
    property bool filterByVirtualDesktop
    property bool filterMinimized
    property var virtualDesktop
}
