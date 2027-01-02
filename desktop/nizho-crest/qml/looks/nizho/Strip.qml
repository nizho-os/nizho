import QtQuick
import "Icons.js" as Icons

// The strip at the panel's lower edge: an icon for each page there is, and at the right the way to Crest's place
// in Settings. The open page's icon is filled and sits 13 px down, in the hill; a name shows under the pointer.
Item {
    id: strip
    property var shell
    readonly property var look: shell.look
    readonly property var pages: look.pages
    function s(v) { return Math.round(v * shell.dpr) / shell.dpr }
    function focusTabs() { tabs.forceActiveFocus(Qt.TabFocusReason) }
    // 0 .. 1: how near the hill is to this place in the strip
    function near(index) { var d = Math.min(1, Math.abs(index - shell.page.place)); return 1 - d * d * (3 - 2 * d) }
    height: shell.geo.openDepth + shell.geo.hillMax

    Item {
        id: tabs
        width: strip.look.tabFirst + strip.look.tabStep * (strip.pages.length - 0.5); height: parent.height
        // one stop for the keyboard: Left and Right go from page to page
        activeFocusOnTab: true
        Accessible.role: Accessible.PageTabList
        Accessible.name: "Pages"
        Accessible.focusable: true
        Keys.onLeftPressed: go(-1)
        Keys.onRightPressed: go(1)
        function go(by) { strip.shell.keyboardUsed = true; strip.shell.showPage(strip.shell.openPage + by) }

        Repeater {
            model: strip.pages
            Item {
                id: tab
                required property int index
                required property var modelData
                readonly property bool open: strip.shell.openPage === index
                readonly property real down: strip.near(index)
                x: strip.s(strip.look.tabFirst - 24 + strip.look.tabStep * index); y: strip.s(292)
                width: strip.s(48); height: strip.s(56)
                Accessible.role: Accessible.PageTab
                Accessible.name: modelData.name
                Accessible.selected: open
                // The keyboard stands on the row of tabs, never on one: a focus action here would come before the press.
                Accessible.focusable: false
                Accessible.onPressAction: strip.shell.showPage(index)
                Rect {
                    shell: strip.shell
                    visible: tab.open && tabs.activeFocus && strip.shell.keyboardUsed
                    x: strip.s(6); y: strip.s(4 + 13 * tab.down); width: strip.s(36); height: strip.s(34); radius: 8
                    color: "transparent"
                    rim: 2; rimColor: strip.look.accent
                }
                Icon { shell: strip.shell; x: strip.s(13); y: strip.s(10 + 13 * tab.down); size: 22; path: tab.modelData.off; opacity: 1 - tab.down; visible: opacity > 0.01; color: area.containsMouse ? strip.look.ink : strip.look.ink2 }
                Icon { shell: strip.shell; x: strip.s(13); y: strip.s(10 + 13 * tab.down); size: 22; path: tab.modelData.on; opacity: tab.down; visible: opacity > 0.01; color: strip.look.ink }
                Text {
                    visible: area.containsMouse && !tab.open
                    x: strip.s((parent.width - width) / 2); y: strip.s(38)
                    textFormat: Text.PlainText
                    text: tab.modelData.name
                    color: strip.look.ink
                    font.pixelSize: 12
                }
                MouseArea {
                    id: area
                    anchors.fill: parent
                    hoverEnabled: true
                    onClicked: { strip.shell.keyboardUsed = false; strip.shell.showPage(tab.index) }
                }
            }
        }
    }
    Button {
        id: bar
        readonly property bool words: strip.look.barButtonW(strip.width) > 40
        // It says what it will do. After it brought the bar back it can also undo that, also the next time Crest opens.
        readonly property bool asked: strip.shell.barKept
        shell: strip.shell
        visible: !!strip.shell.barButton
        x: strip.s(strip.width - strip.look.barButtonGap - width); y: strip.s(296)
        width: strip.s(strip.look.barButtonW(strip.width)); height: strip.s(32)
        fill: strip.look.track
        weight: Font.Medium
        label: asked ? "Hide top bar" : "Show top bar"
        text: words ? label : ""
        path: words ? "" : Icons.alignTop
        iconColor: strip.look.ink2
        onActivated: { strip.shell.host.keepBar(strip.shell.win, !asked); strip.shell.win.barKept = !asked }
    }
    Button {
        shell: strip.shell
        x: strip.s(strip.width - 64); y: strip.s(293)
        width: strip.s(40); height: strip.s(40)
        iconSize: 22
        path: Icons.gearSix
        iconColor: strip.look.ink2
        label: "Crest in Settings"
        onActivated: { strip.shell.host.open("settings"); strip.shell.closePanel() }
    }
}
