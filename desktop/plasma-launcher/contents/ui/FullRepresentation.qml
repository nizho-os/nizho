/*
    The launcher popup: search on top, then the pinned apps, then all apps as an
    A-Z list in two columns or a grid, and the account and session buttons along
    the bottom. While typing it is only as tall as its results. There are no categories: people search or scroll the A-Z list, and
    a category list sorted apps into groups nobody looked in (launcher research,
    2026-11-12).

    Typing searches apps and settings on this computer only. Ctrl+1 to Ctrl+9
    open the first nine results; "=" works out a sum, here, without the network.

    SPDX-License-Identifier: GPL-3.0-or-later
*/

pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Layouts
import QtQuick.Shapes
import QtQuick.Controls as QQC2
import org.kde.plasma.plasmoid
import org.kde.plasma.components as PC3
import org.kde.plasma.extras as PlasmaExtras
import org.kde.plasma.private.kicker as Kicker
import org.kde.plasma.private.sessions as Sessions
import org.kde.kirigami as Kirigami
import org.kde.coreaddons as KCoreAddons
import org.kde.kitemmodels as KItemModels

import "Calc.js" as Calc
import "HiddenApps.js" as HiddenApps
import "Look.js" as Look
import "Match.js" as Match

Item {
    id: full

    // The launcher holds Plasma's colours itself: a part inside that asks for them before the launcher is
    // in its popup (Accent does) got black instead of the accent when nothing here asked first.
    Kirigami.Theme.inherit: true

    // The user's accent for selection and focus rings, re-read each time the popup opens.
    Accent { id: acc }

    // Typing while a grid, list or button has focus still searches: the key goes to the search field.
    Keys.onPressed: event => {
        if (!searchField.activeFocus && event.text.length > 0 && event.text.trim().length > 0
                && !(event.modifiers & (Qt.ControlModifier | Qt.AltModifier | Qt.MetaModifier))) {
            searchField.forceActiveFocus();
            searchField.insert(searchField.cursorPosition, event.text);
            event.accepted = true;
        }
    }

    readonly property int unit: Kirigami.Units.gridUnit
    // Less on a short screen, so the popup never runs under its edge.
    readonly property int fullHeight: Math.max(unit * 26, Math.min(unit * 39, Screen.height - unit * 5))
    // While typing, the popup is as tall as the results: no empty panel under two lines.
    readonly property int wantedHeight: searching ? Math.min(fullHeight, content.implicitHeight) : fullHeight
    Layout.preferredWidth: unit * 37
    Layout.preferredHeight: wantedHeight
    Layout.minimumWidth: unit * 28
    // The smallest size too: Plasma does not grow a popup back to its preferred size by itself.
    Layout.minimumHeight: wantedHeight
    Layout.maximumHeight: searching ? wantedHeight : -1

    readonly property bool searching: searchField.text.length > 0
    // "=12*8", or a bare "12*8" (digits and operators only, so never an app name): a sum, worked out
    // here. Null when the text is not one.
    readonly property bool sumAsked: searchField.text.startsWith("=")
    readonly property var sum: sumAsked ? Calc.evaluate(searchField.text.slice(1), Qt.locale().decimalPoint)
        : /[0-9]/.test(searchField.text) && /[0-9.)]\s*[-+*\/%^×÷]/.test(searchField.text) ? Calc.evaluate(searchField.text, Qt.locale().decimalPoint) : null
    readonly property bool asGrid: Plasmoid.configuration.allAppsAsGrid

    // modelForRow() creates no binding dependency, so `refreshes` is bumped
    // whenever the root model rebuilds itself. Row 1 is "All Applications".
    property int refreshes: 0
    readonly property Kicker.AppsModel allAppsModel: {
        refreshes;
        return root.rootModel.count > 1 ? root.rootModel.modelForRow(1) : null;
    }
    readonly property var searchModel: root.runnerModel.count ? root.runnerModel.modelForRow(0) : null
    SearchList {
        id: results
        source: full.searchModel
        typed: searchField.text.startsWith("=") ? "" : searchField.text
        // The row the keyboard is on stays the same row while more results come in.
        chosen: searchView.activeFocus ? searchView.currentIndex : -1
        onMoved: to => searchView.currentIndex = to
    }

    // All apps without the technical ones, and no second "Settings" (HiddenApps.js).
    component Shown: KItemModels.KSortFilterProxyModel {
        property var keeps: HiddenApps.inList
        filterRowCallback: (row, parent) => keeps(sourceModel.data(sourceModel.index(row, 0, parent), sourceModel.KItemModels.KRoleNames.role("favoriteId")))
    }
    Shown { id: allShown; sourceModel: full.allAppsModel }
    Shown { id: recentShown; sourceModel: root.recentModel; keeps: HiddenApps.inSearch }

    // The launcher's own colours, by day and by night (Look.js).
    readonly property var look: Look.colours(root.look === "dark")

    // An icon and its name. A name takes one line where it fits; when one name of a grid needs two, every tile
    // of that grid is two lines tall, so the icons of a row stay level.
    function tileHeight(lines) {
        return Kirigami.Units.iconSizes.large + Kirigami.Units.smallSpacing * (lines > 1 ? 5 : 7) + Math.ceil(tileFont.lineSpacing) * lines;
    }
    FontMetrics { id: tileFont; font: Kirigami.Theme.defaultFont }
    // A row of the A to Z list: 44 at the usual text size, and never less than its two lines need with large text.
    readonly property int rowHeight: Math.max(Math.round(unit * 2.45), Math.ceil(tileFont.lineSpacing * 1.9) + Kirigami.Units.smallSpacing * 2)

    // Highlights, tiles and fields share the popups' cut corners (CutRect).
    readonly property real cut: Math.round(Kirigami.Units.smallSpacing * 1.5)
    readonly property color hoverBackground: look.hover

    // The popup's ground in the launcher's colour: Plasma draws every popup in its style's grey. It lies inside
    // the popup's own border line and has its cut corners, where the popup has them (not along a screen edge).
    // Plain rectangles and four small corners: one large shape cost 20 ms at every opening without a graphics card.
    Item {
        id: ground

        readonly property var popup: full.Window.window
        readonly property bool known: popup !== null && popup.leftPadding !== undefined && popup.borders !== undefined
        function border(edge) { return known && (popup.borders & edge) ? 1 : 0 }
        readonly property int l: border(Qt.LeftEdge)
        readonly property int t: border(Qt.TopEdge)
        readonly property int r: border(Qt.RightEdge)
        readonly property int b: border(Qt.BottomEdge)
        // The popup's corners are cut by 10 (desktop/plasma-style/make-panel-svg.py); inside its line a little less.
        readonly property real cut: 9.4
        readonly property bool cutTop: l + r + t > 0 && t === 1
        readonly property bool cutBottom: l + r + b > 0 && b === 1

        visible: known
        z: -1
        x: known ? l - popup.leftPadding : 0
        y: known ? t - popup.topPadding : 0
        width: known ? full.width + popup.leftPadding + popup.rightPadding - l - r : 0
        height: known ? full.height + popup.topPadding + popup.bottomPadding - t - b : 0

        Rectangle {
            y: ground.cutTop ? ground.cut : 0
            width: parent.width
            height: parent.height - y - (ground.cutBottom ? ground.cut : 0)
            color: full.look.panel
        }
        Repeater {
            model: [{ top: true, on: ground.cutTop }, { top: false, on: ground.cutBottom }]
            // A strip between two corners; a side along a screen edge has no corner and is filled to the end.
            Item {
                id: strip
                required property var modelData
                readonly property real leftCut: ground.l ? ground.cut : 0
                readonly property real rightCut: ground.r ? ground.cut : 0
                visible: modelData.on
                y: modelData.top ? 0 : ground.height - ground.cut
                width: ground.width
                height: ground.cut
                Rectangle { x: strip.leftCut; width: parent.width - strip.leftCut - strip.rightCut; height: parent.height; color: full.look.panel }
                Repeater {
                    model: [{ at: 0, on: strip.leftCut > 0, flip: false }, { at: strip.width - ground.cut, on: strip.rightCut > 0, flip: true }]
                    Shape {
                        id: corner
                        required property var modelData
                        visible: modelData.on
                        x: modelData.at
                        width: ground.cut
                        height: ground.cut
                        preferredRendererType: Shape.CurveRenderer
                        ShapePath {
                            fillColor: full.look.panel
                            strokeColor: "transparent"
                            strokeWidth: -1
                            // The triangle that is left of a square when its outer corner is cut away.
                            startX: corner.modelData.flip ? 0 : ground.cut
                            startY: strip.modelData.top ? ground.cut : 0
                            PathLine { x: corner.modelData.flip ? 0 : ground.cut; y: strip.modelData.top ? 0 : ground.cut }
                            PathLine { x: corner.modelData.flip ? ground.cut : 0; y: strip.modelData.top ? ground.cut : 0 }
                            PathLine { x: corner.modelData.flip ? 0 : ground.cut; y: strip.modelData.top ? ground.cut : 0 }
                        }
                    }
                }
            }
        }
    }

    Connections {
        target: root.rootModel
        function onRefreshed() {
            full.refreshes += 1;
        }
    }

    Connections {
        target: root
        function onExpandedChanged() {
            if (root.expanded) {
                searchField.text = "";
                scroller.contentItem.contentY = 0;
                listScroller.contentItem.contentY = 0;
                searchField.forceActiveFocus();
                acc.refresh();
                clearRecent.sure = false;
            }
        }
    }

    function launch(model, index) {
        if (!model || index < 0) {
            return;
        }
        if (model === allShown || model === recentShown) {
            index = model.mapToSource(model.index(index, 0)).row;
            model = model.sourceModel;
            if (!model || index < 0) {
                return;
            }
        }
        model.trigger(index, "", null);
        root.expanded = false;
    }

    // Opens a line of the search.
    function openResult(n) {
        const entry = results.entries[n];
        if (!full.searching || !entry) {
            return;
        }
        if (entry.page) {
            root.openPlace(entry.page);
        } else {
            full.searchModel.trigger(entry.row, "", null);
        }
        root.expanded = false;
    }

    function openPinMenu(item, x, y, favoriteId, index, fromPinned) {
        if (!favoriteId) {
            return;
        }
        pinMenu.favoriteId = favoriteId;
        pinMenu.index = index;
        pinMenu.fromPinned = fromPinned === true;
        pinMenu.pinned = root.rootModel.favoritesModel.isFavorite(favoriteId);
        pinMenu.visualParent = item;
        pinMenu.open(x, y);
    }

    // Keeps the app the keyboard is on in sight, in whichever of the two views scrolls.
    function reveal(item) {
        const flick = scroller.pinnedStay ? listScroller.contentItem : scroller.contentItem;
        const y = item.mapToItem(flick.contentItem, 0, 0).y;
        flick.contentY = Math.max(0, Math.min(y - full.unit * 4, flick.contentHeight - flick.height));
    }

    function focusFirst(view) {
        if (view && view.count > 0) {
            view.currentIndex = 0;
            view.forceActiveFocus(Qt.TabFocusReason);
        }
    }

    PlasmaExtras.Menu {
        id: pinMenu
        property string favoriteId: ""
        // isFavorite() is not a binding source, so it is read on each open.
        property bool pinned: false
        // Where the pin sits in the pinned list, when the menu came from there.
        property int index: -1
        property bool fromPinned: false

        PlasmaExtras.MenuItem {
            text: pinMenu.pinned ? i18nc("@action:inmenu", "Unpin") : i18nc("@action:inmenu", "Pin")
            icon: pinMenu.pinned ? "window-unpin" : "window-pin"
            onClicked: {
                const favorites = root.rootModel.favoritesModel;
                if (pinMenu.pinned) {
                    favorites.removeFavorite(pinMenu.favoriteId);
                } else {
                    favorites.addFavorite(pinMenu.favoriteId, -1);
                }
            }
        }
        PlasmaExtras.MenuItem {
            text: i18nc("@action:inmenu", "Move earlier")
            icon: "go-previous"
            visible: pinMenu.pinned && pinMenu.fromPinned
            enabled: pinMenu.index > 0
            onClicked: root.rootModel.favoritesModel.moveRow(pinMenu.index, pinMenu.index - 1)
        }
        PlasmaExtras.MenuItem {
            text: i18nc("@action:inmenu", "Move later")
            icon: "go-next"
            visible: pinMenu.pinned && pinMenu.fromPinned
            enabled: pinMenu.index >= 0 && pinMenu.index < pinnedView.count - 1
            onClicked: root.rootModel.favoritesModel.moveRow(pinMenu.index, pinMenu.index + 1)
        }
    }

    Sessions.SessionManagement {
        id: session
    }

    KCoreAddons.KUser {
        id: kuser
    }

    ColumnLayout {
        id: content
        anchors.fill: parent
        spacing: 0

        // The search field with the popups' cut corners. The frame is drawn
        // behind the field rather than as its background: Plasma's TextField
        // sizes itself from its background, which loops with a Shape.
        Item {
            id: searchBox
            Layout.fillWidth: true
            Layout.margins: Kirigami.Units.largeSpacing
            Layout.bottomMargin: Kirigami.Units.smallSpacing
            implicitHeight: Math.round(full.unit * 2.45)

            CutRect {
                anchors.fill: parent
                cut: full.cut
                color: full.look.field
                borderWidth: 1
                borderColor: searchField.activeFocus ? acc.accent : full.look.edge
            }

            // Phosphor's magnifying glass (MIT, contents/icons/LICENSE), in the colour of the hint.
            Kirigami.Icon {
                id: searchSign
                readonly property int size: full.unit
                readonly property int gap: Math.round(full.unit * 0.67)
                x: searchField.effectiveHorizontalAlignment === TextInput.AlignRight ? parent.width - gap - size : gap
                anchors.verticalCenter: parent.verticalCenter
                width: size
                height: size
                roundToIconSize: false
                isMask: true
                color: full.look.quiet
                source: Qt.resolvedUrl("../icons/magnifying-glass.svg")
                Accessible.ignored: true
            }

            PC3.TextField {
                id: searchField

                anchors.fill: parent
                placeholderText: i18nc("@info:placeholder", "Search apps and settings")
                placeholderTextColor: full.look.quiet
                font.pointSize: Kirigami.Theme.defaultFont.pointSize * 1.125
                focus: true
                background: null
                Accessible.name: placeholderText
                Accessible.searchEdit: true
                // The frame is our own, so the paddings are too: the sign stands on the side the text starts from.
                readonly property int signSpace: searchSign.size + searchSign.gap * 2
                leftPadding: effectiveHorizontalAlignment === TextInput.AlignRight ? Kirigami.Units.largeSpacing : signSpace
                rightPadding: effectiveHorizontalAlignment === TextInput.AlignRight ? signSpace : Kirigami.Units.largeSpacing

                // A sum is not sent to the search: only "=" text is worked out, here.
                onTextChanged: {
                    root.runnerModel.query = text.startsWith("=") ? "" : text;
                }

                Keys.onDownPressed: full.searching ? full.focusFirst(searchView) : full.focusFirst(pinnedView)
                Keys.onReturnPressed: full.openResult(0)
                Keys.onEnterPressed: full.openResult(0)
                // Ctrl+1 .. Ctrl+9 open that result (plain digits are part of what you type).
                Keys.onPressed: event => {
                    if ((event.modifiers & Qt.ControlModifier) && event.key >= Qt.Key_1 && event.key <= Qt.Key_9) {
                        full.openResult(event.key - Qt.Key_1);
                        event.accepted = true;
                    }
                }
            }
        }

        // --- While typing: the sum, or the results ---------------------------
        ColumnLayout {
            visible: full.searching
            Layout.fillWidth: true
            Layout.fillHeight: true
            spacing: 0

            // "=12*8" -> 96, worked out here. Enter copies it.
            QQC2.AbstractButton {
                id: sumRow
                visible: full.sumAsked || full.sum !== null
                Layout.fillWidth: true
                implicitWidth: full.unit * 20
                Layout.leftMargin: Kirigami.Units.largeSpacing
                Layout.rightMargin: Kirigami.Units.largeSpacing
                implicitHeight: Math.round(full.unit * 3.2)
                text: full.sum !== null ? Calc.format(full.sum) : i18nc("@info", "Type a sum, for example =12*8")
                Accessible.name: full.sum !== null ? i18nc("@info %1 is a number", "Answer %1. Press to copy it", text) : text
                onClicked: if (full.sum !== null) { clip.text = text; clip.selectAll(); clip.copy(); root.expanded = false; }
                background: CutRect {
                    cut: full.cut
                    color: full.hoverBackground
                }
                contentItem: RowLayout {
                    spacing: Kirigami.Units.largeSpacing
                    PC3.Label {
                        Layout.leftMargin: Kirigami.Units.largeSpacing
                        text: "="
                        font.pointSize: Kirigami.Theme.defaultFont.pointSize * 1.6
                        font.weight: Font.DemiBold
                        opacity: 0.75
                    }
                    PC3.Label {
                        Layout.fillWidth: true
                        text: sumRow.text
                        font.pointSize: full.sum !== null ? Kirigami.Theme.defaultFont.pointSize * 1.6 : Kirigami.Theme.defaultFont.pointSize
                        opacity: full.sum !== null ? 1 : 0.75
                        elide: Text.ElideRight
                    }
                    PC3.Label {
                        visible: full.sum !== null
                        Layout.rightMargin: Kirigami.Units.largeSpacing
                        text: i18nc("@info pressing Enter copies the answer", "Enter copies")
                        font: Kirigami.Theme.smallFont
                        opacity: 0.75
                    }
                }
                TextEdit { id: clip; visible: false }
                Connections {
                    target: searchField
                    function onAccepted() {
                        if (sumRow.visible) {
                            sumRow.clicked();
                        }
                    }
                }
            }

            ListView {
                id: searchView

                readonly property int leadHeight: Math.round(full.unit * 4.2)
                readonly property int rowHeight: Math.round(full.unit * 2.9)
                readonly property int emptyHeight: full.unit * 6
                // Worked out, not contentHeight: that is only an estimate while rows are off screen.
                readonly property int rowsHeight: count > 0 ? leadHeight + (count - 1) * (rowHeight + spacing)
                    : sumRow.visible ? 0 : emptyHeight

                visible: !full.sumAsked
                Layout.fillWidth: true
                Layout.fillHeight: true
                Layout.topMargin: Kirigami.Units.smallSpacing
                Layout.preferredHeight: rowsHeight
                clip: true
                spacing: 2
                leftMargin: Kirigami.Units.largeSpacing
                // The scroll bar lies over the list and draws a line down its own left edge, which
                // ran through the key labels. Rows end before it, whenever it shows.
                rightMargin: searchBar.visible ? searchBar.width + Kirigami.Units.smallSpacing : Kirigami.Units.largeSpacing
                boundsBehavior: Flickable.StopAtBounds
                activeFocusOnTab: true
                model: results.lines
                Accessible.name: i18nc("@label", "Results")
                Accessible.role: Accessible.List
                PC3.ScrollBar.vertical: PC3.ScrollBar { id: searchBar }

                Keys.onReturnPressed: full.openResult(currentIndex)
                Keys.onEnterPressed: full.openResult(currentIndex)
                Keys.onUpPressed: event => {
                    if (currentIndex <= 0) {
                        searchField.forceActiveFocus();
                    } else {
                        event.accepted = false;
                    }
                }

                // The first row is taller than the others and stands partly over this space (ResultSlot.qml).
                header: Item { height: searchView.leadHeight - searchView.rowHeight }
                onCurrentIndexChanged: if (currentIndex === 0) positionViewAtBeginning()

                delegate: ResultSlot {
                    id: slot
                    width: searchView.width - searchView.leftMargin - searchView.rightMargin
                    leadHeight: searchView.leadHeight
                    rowHeight: searchView.rowHeight

                    AppRow {
                        index: slot.index
                        model: slot.model
                        view: searchView
                        entry: results.entries[index] ?? ({})
                        // Enter in the search field opens the first result, so it is marked while typing.
                        lead: slot.lead
                        marked: lead && searchField.activeFocus
                        width: slot.width
                        height: parent.height
                        keyHint: lead ? i18nc("@info pressing Enter opens this app", "Enter opens")
                            : index < 9 ? i18nc("@info keyboard shortcut, %1 is a digit", "Ctrl+%1", index + 1) : ""
                    }
                }

                PlasmaExtras.PlaceholderMessage {
                    anchors.centerIn: parent
                    width: parent.width - full.unit * 4
                    visible: full.searching && !root.runnerModel.querying && searchView.count === 0 && !sumRow.visible
                    text: i18nc("@info:status", "No app or setting by that name")
                }
            }

            Rule {
                visible: !sumRow.visible
                Layout.topMargin: Kirigami.Units.largeSpacing
                Layout.leftMargin: Kirigami.Units.largeSpacing
                Layout.rightMargin: Kirigami.Units.largeSpacing
            }
            PC3.Label {
                visible: !sumRow.visible
                Layout.fillWidth: true
                Layout.margins: Kirigami.Units.largeSpacing
                Layout.leftMargin: Kirigami.Units.largeSpacing * 2
                text: i18nc("@info", "Start with = to work out a sum, for example =12*8")
                font: Kirigami.Theme.smallFont
                opacity: 0.75
                wrapMode: Text.Wrap
            }
            Rule {
                Layout.topMargin: sumRow.visible ? Kirigami.Units.largeSpacing : 0
                Layout.leftMargin: Kirigami.Units.largeSpacing
                Layout.rightMargin: Kirigami.Units.largeSpacing
            }
            // Said where it is true: the launcher's search runs only the apps and settings runners.
            PC3.Label {
                Layout.fillWidth: true
                Layout.margins: Kirigami.Units.largeSpacing
                Layout.leftMargin: Kirigami.Units.largeSpacing * 2
                text: i18nc("@info", "Searches apps and settings on this computer. Nothing you type is sent online.")
                font: Kirigami.Theme.smallFont
                opacity: 0.75
                wrapMode: Text.Wrap
            }
            // Keeps a sum at the top if the popup is taller than it needs to be.
            Item {
                visible: !searchView.visible || searchView.count === 0
                Layout.fillHeight: true
            }
        }

        // --- Not typing: pinned apps, then all apps ---------------------------
        // The pinned apps stay where they are and only the list under them scrolls (listScroller). Where the list
        // would keep fewer than three rows of its own (a small screen with large text, or many pins), everything
        // scrolls together instead (scroller), so that every app can still be reached.
        PC3.ScrollView {
            id: scroller

            readonly property bool pinnedStay: Look.pinnedStays(height - head.height, allList.cellHeight, 3)
            visible: !full.searching
            Layout.fillWidth: true
            Layout.fillHeight: true
            PC3.ScrollBar.horizontal.policy: PC3.ScrollBar.AlwaysOff

            ColumnLayout {
                width: scroller.availableWidth
                spacing: 0

                ColumnLayout {
                    id: head
                    Layout.fillWidth: true
                    spacing: 0

                    RowLayout {
                        Layout.fillWidth: true
                        Layout.leftMargin: Kirigami.Units.largeSpacing * 2
                        Layout.rightMargin: Kirigami.Units.largeSpacing
                        PC3.Label {
                            Layout.fillWidth: true
                            text: i18nc("@title pinned apps", "Pinned")
                            font.weight: Font.DemiBold
                            Accessible.role: Accessible.Heading
                        }
                        PC3.ToolButton {
                            text: Plasmoid.configuration.showRecent ? i18nc("@action:button", "Hide recent") : i18nc("@action:button", "Show recent")
                            PC3.ToolTip.text: i18nc("@info:tooltip", "Recent apps are kept only on this computer")
                            PC3.ToolTip.visible: hovered
                            PC3.ToolTip.delay: Kirigami.Units.toolTipDelay
                            onClicked: Plasmoid.configuration.showRecent = !Plasmoid.configuration.showRecent
                        }
                    }

                    GridView {
                        id: pinnedView

                        readonly property int columns: 6
                        // How many of its names need a second line (AppTile counts).
                        property int wrapped: 0
                        Layout.fillWidth: true
                        Layout.preferredHeight: Math.max(1, Math.ceil(count / columns)) * cellHeight
                        interactive: false
                        leftMargin: Kirigami.Units.largeSpacing
                        rightMargin: Kirigami.Units.largeSpacing
                        cellWidth: Math.floor((width - leftMargin - rightMargin) / columns)
                        cellHeight: full.tileHeight(wrapped > 0 ? 2 : 1)
                        keyNavigationWraps: false
                        activeFocusOnTab: true
                        model: root.rootModel.favoritesModel
                        Accessible.name: i18nc("@label", "Pinned apps")
                        Accessible.role: Accessible.List

                        // Back from the list with the keyboard: the pinned apps are at the top.
                        onActiveFocusChanged: if (activeFocus) scroller.contentItem.contentY = 0
                        Keys.onReturnPressed: full.launch(model, currentIndex)
                        Keys.onEnterPressed: full.launch(model, currentIndex)
                        Keys.onUpPressed: event => {
                            if (currentIndex < columns) {
                                searchField.forceActiveFocus();
                            } else {
                                event.accepted = false;
                            }
                        }
                        Keys.onDownPressed: event => {
                            if (currentIndex + columns >= count) {
                                full.focusFirst(Plasmoid.configuration.showRecent && recentView.count > 0 ? recentView
                                    : (full.asGrid ? allGrid : allList));
                            } else {
                                event.accepted = false;
                            }
                        }

                        delegate: AppTile {
                            view: pinnedView
                            shortName: true
                        }

                        PlasmaExtras.PlaceholderMessage {
                            anchors.centerIn: parent
                            width: parent.width - full.unit * 4
                            visible: pinnedView.count === 0
                            text: i18nc("@info", "No pinned apps")
                            explanation: i18nc("@info", "Right-click an app and choose Pin.")
                        }
                    }

                    // Recent apps: off until the user turns them on, and only kept on this computer.
                    RowLayout {
                        visible: Plasmoid.configuration.showRecent
                        Layout.fillWidth: true
                        Layout.leftMargin: Kirigami.Units.largeSpacing * 2
                        Layout.rightMargin: Kirigami.Units.largeSpacing
                        PC3.Label {
                            Layout.fillWidth: true
                            text: i18nc("@title recently opened apps", "Recent")
                            font.weight: Font.DemiBold
                            Accessible.role: Accessible.Heading
                        }
                        PC3.ToolButton {
                            visible: recentView.count > 0
                            text: clearRecent.sure ? i18nc("@action:button asks once more", "Clear recent apps?") : i18nc("@action:button forget the recent apps", "Clear")
                            PC3.ToolTip.text: i18nc("@info:tooltip", "Forget which apps you opened recently")
                            PC3.ToolTip.visible: hovered
                            PC3.ToolTip.delay: Kirigami.Units.toolTipDelay
                            onClicked: clearRecent.press()
                            AskOnce { id: clearRecent; onAgreed: root.recentModel.trigger(0, "_kicker_forgetAll", null) }
                        }
                    }
                    GridView {
                        id: recentView

                        property int wrapped: 0
                        visible: Plasmoid.configuration.showRecent && count > 0
                        interactive: false
                        Layout.fillWidth: true
                        Layout.preferredHeight: visible ? cellHeight : 0
                        leftMargin: Kirigami.Units.largeSpacing
                        rightMargin: Kirigami.Units.largeSpacing
                        cellWidth: Math.floor((width - leftMargin - rightMargin) / 6)
                        cellHeight: full.tileHeight(wrapped > 0 ? 2 : 1)
                        activeFocusOnTab: true
                        keyNavigationWraps: false
                        model: recentShown
                        Accessible.name: i18nc("@label", "Recent apps")
                        Accessible.role: Accessible.List
                        // One row of six is shown.
                        onCurrentIndexChanged: if (currentIndex > 5) currentIndex = 5
                        Keys.onReturnPressed: full.launch(model, currentIndex)
                        Keys.onEnterPressed: full.launch(model, currentIndex)
                        delegate: AppTile {
                            view: recentView
                            shortName: true
                        }
                    }

                    Rule {
                        Layout.leftMargin: Kirigami.Units.largeSpacing * 2
                        Layout.rightMargin: Kirigami.Units.largeSpacing * 2
                        Layout.topMargin: Kirigami.Units.smallSpacing
                        Layout.bottomMargin: Kirigami.Units.smallSpacing
                    }

                    RowLayout {
                        Layout.fillWidth: true
                        Layout.leftMargin: Kirigami.Units.largeSpacing * 2
                        Layout.rightMargin: Kirigami.Units.largeSpacing * 2
                        Layout.bottomMargin: Kirigami.Units.smallSpacing
                        spacing: Kirigami.Units.smallSpacing
                        PC3.Label {
                            Layout.fillWidth: true
                            text: i18nc("@title", "All apps")
                            font.weight: Font.DemiBold
                            Accessible.role: Accessible.Heading
                        }
                        // Grid or A-Z: a choice, remembered (people asked for both; launcher research).
                        Choice {
                            text: i18nc("@action:button show all apps as a grid", "Grid")
                            chosen: full.asGrid
                            onClicked: Plasmoid.configuration.allAppsAsGrid = true
                        }
                        Choice {
                            text: i18nc("@action:button show all apps as an alphabetical list", "A–Z")
                            chosen: !full.asGrid
                            onClicked: Plasmoid.configuration.allAppsAsGrid = false
                        }
                    }
                }

                PC3.ScrollView {
                    id: listScroller

                    Layout.fillWidth: true
                    Layout.preferredHeight: scroller.pinnedStay ? Math.floor(scroller.height - head.height) : lists.height
                    PC3.ScrollBar.horizontal.policy: PC3.ScrollBar.AlwaysOff

                    Item {
                        id: lists
                        width: listScroller.availableWidth
                        height: full.asGrid ? allGrid.height : allList.height
                        implicitWidth: width
                        implicitHeight: height

                        // A to Z in two columns, read down the first and then down the second. The letter sits
                        // beside the first app of its letter, so letters take no rows of their own.
                        GridView {
                            id: allList

                            readonly property int rows: Math.max(1, Math.ceil(count / 2))
                            visible: !full.asGrid
                            width: parent.width
                            height: rows * cellHeight
                            interactive: false
                            flow: GridView.FlowTopToBottom
                            leftMargin: Kirigami.Units.largeSpacing
                            cellWidth: Math.floor((width - leftMargin - Kirigami.Units.largeSpacing) / 2)
                            cellHeight: full.rowHeight
                            keyNavigationWraps: false
                            activeFocusOnTab: true
                            // Only the view that shows holds the apps: the other one would build every row a second time at each opening.
                            model: full.asGrid ? null : allShown
                            Accessible.name: i18nc("@label", "All apps")
                            Accessible.role: Accessible.List

                            Keys.onReturnPressed: full.launch(model, currentIndex)
                            Keys.onEnterPressed: full.launch(model, currentIndex)
                            onCurrentItemChanged: if (currentItem && activeFocus) full.reveal(currentItem)

                            delegate: AppRow {
                                view: allList
                                width: allList.cellWidth
                                height: allList.cellHeight
                                inList: true
                                letter: {
                                    const own = Match.letter(model.display);
                                    const above = index % allList.rows === 0 ? ""
                                        : Match.letter(allList.model.data(allList.model.index(index - 1, 0), Qt.DisplayRole));
                                    return own !== above ? own : "";
                                }
                            }
                        }

                        GridView {
                            id: allGrid

                            property int wrapped: 0
                            visible: full.asGrid
                            width: parent.width
                            height: Math.max(1, Math.ceil(count / 6)) * cellHeight
                            interactive: false
                            leftMargin: Kirigami.Units.largeSpacing
                            rightMargin: Kirigami.Units.largeSpacing
                            cellWidth: Math.floor((width - leftMargin - rightMargin) / 6)
                            cellHeight: full.tileHeight(wrapped > 0 ? 2 : 1)
                            activeFocusOnTab: true
                            keyNavigationWraps: false
                            model: full.asGrid ? allShown : null
                            Accessible.name: i18nc("@label", "All apps")
                            Accessible.role: Accessible.List
                            Keys.onReturnPressed: full.launch(model, currentIndex)
                            Keys.onEnterPressed: full.launch(model, currentIndex)
                            onCurrentItemChanged: if (currentItem && activeFocus) full.reveal(currentItem)
                            delegate: AppTile {
                                view: allGrid
                            }
                        }
                    }
                }
            }
        }

        Rule {
            visible: !full.searching
        }

        RowLayout {
            visible: !full.searching
            Layout.fillWidth: true
            Layout.margins: Kirigami.Units.largeSpacing
            Layout.leftMargin: Kirigami.Units.largeSpacing * 2
            Layout.topMargin: Kirigami.Units.smallSpacing
            Layout.bottomMargin: Kirigami.Units.smallSpacing
            spacing: Math.round(Kirigami.Units.smallSpacing * 1.5)

            // The account picture, only when there is one. No placeholder disc with a letter.
            Kirigami.ShadowedImage {
                id: face
                Layout.preferredWidth: Math.round(full.unit * 1.8)
                Layout.preferredHeight: Layout.preferredWidth
                Layout.rightMargin: Kirigami.Units.smallSpacing
                source: kuser.faceIconUrl
                radius: width / 2
                fillMode: Image.PreserveAspectCrop
                visible: status === Image.Ready
                Accessible.ignored: true
            }

            PC3.Label {
                id: account
                text: kuser.fullName || kuser.loginName
                textFormat: Text.PlainText
                elide: Text.ElideRight
                Layout.maximumWidth: full.unit * 14
            }

            Item {
                Layout.fillWidth: true
            }

            // Lock, log out, restart, shut down: Phosphor's signs (MIT, contents/icons/LICENSE).
            Sign {
                visible: session.canLock
                picture: "lock-simple"
                text: i18nc("@action:button", "Lock")
                onClicked: {
                    root.expanded = false;
                    session.lock();
                }
            }
            Sign {
                visible: session.canLogout
                picture: "sign-out"
                text: i18nc("@action:button", "Log Out")
                onClicked: {
                    root.expanded = false;
                    session.requestLogout();
                }
            }
            Sign {
                visible: session.canReboot
                picture: "arrow-clockwise"
                text: i18nc("@action:button", "Restart")
                onClicked: {
                    root.expanded = false;
                    session.requestReboot();
                }
            }
            Sign {
                visible: session.canShutdown
                picture: "power"
                text: i18nc("@action:button", "Shut Down")
                onClicked: {
                    root.expanded = false;
                    session.requestShutdown();
                }
            }
        }
    }

    // Nizho's line: under the words typed, down to the app that Enter opens. Drawn only when it is
    // true: there is a first result and the search field has the keyboard.
    Shape {
        id: line

        readonly property bool wanted: full.searching && searchField.activeFocus && searchView.visible && searchView.count > 0
            && !sumRow.visible && searchView.contentY <= searchView.originY && !full.LayoutMirroring.enabled && searchField.effectiveHorizontalAlignment !== TextInput.AlignRight
        readonly property real edge: Kirigami.Units.largeSpacing + 1
        readonly property real under: Math.round(searchBox.y + searchBox.height * 0.5 + searchField.contentHeight / 2) + 2
        readonly property real from: searchBox.x + searchField.leftPadding
        readonly property real to: Math.min(from + searchField.contentWidth, searchBox.x + searchBox.width - searchField.rightPadding)
        readonly property real resultTop: searchView.mapToItem(full, 0, 0).y + (full.wantedHeight, searchView.y, 0)
        readonly property real bend: Math.min(from - edge, full.unit * 1.6)

        // Drawn in screen pixels: the straight parts fill whole rows and columns.
        PixelGrid { id: grid; item: full; active: line.wanted }
        readonly property int thick: grid.thick(2)
        function on(place) { return Math.round(place * grid.ratio) + (thick % 2) / 2 }

        anchors.fill: parent
        visible: wanted
        transform: [Scale { xScale: 1 / grid.ratio; yScale: 1 / grid.ratio }, Translate { x: grid.x; y: grid.y }]
        preferredRendererType: Shape.CurveRenderer
        ShapePath {
            strokeColor: root.look === "dark" ? acc.accent : acc.accentText
            strokeWidth: line.thick
            fillColor: "transparent"
            capStyle: ShapePath.RoundCap
            startX: line.on(line.to)
            startY: line.on(line.under)
            PathLine { x: line.on(line.edge + line.bend); y: line.on(line.under) }
            PathQuad { x: line.on(line.edge); y: line.on(line.under + line.bend); controlX: line.on(line.edge); controlY: line.on(line.under) }
            PathLine { x: line.on(line.edge); y: line.on(line.resultTop + searchView.leadHeight) }
        }
    }

    // A dividing line in the launcher's own grey.
    component Rule: Rectangle {
        Layout.fillWidth: true
        implicitHeight: 1
        color: full.look.rule
    }

    // "Grid" or "A-Z": the chosen one stands on a plate.
    component Choice: QQC2.AbstractButton {
        id: choice

        property bool chosen: false

        implicitWidth: Math.max(Math.round(full.unit * 2.55), word.implicitWidth + Kirigami.Units.largeSpacing * 2)
        implicitHeight: Math.max(Math.round(full.unit * 1.45), word.implicitHeight + Kirigami.Units.smallSpacing)
        hoverEnabled: true
        focusPolicy: Qt.TabFocus
        Accessible.role: Accessible.RadioButton
        Accessible.checkable: true
        Accessible.checked: chosen
        Keys.onReturnPressed: clicked()
        Keys.onEnterPressed: clicked()

        background: Rectangle {
            radius: Math.round(full.unit / 3)
            color: choice.chosen ? full.look.plate : choice.hovered ? full.look.hover : "transparent"
            border.width: choice.chosen || choice.visualFocus ? 1 : 0
            border.color: choice.visualFocus ? acc.accent : full.look.edge
        }
        contentItem: PC3.Label {
            id: word
            text: choice.text
            horizontalAlignment: Text.AlignHCenter
            verticalAlignment: Text.AlignVCenter
            color: choice.chosen ? Kirigami.Theme.textColor : full.look.quiet
        }
    }

    // One of the four signs at the bottom, in the colour of the text.
    component Sign: QQC2.AbstractButton {
        id: sign

        required property string picture

        implicitWidth: Math.round(full.unit * 1.8)
        implicitHeight: implicitWidth
        hoverEnabled: true
        focusPolicy: Qt.TabFocus
        PC3.ToolTip.text: text
        PC3.ToolTip.visible: hovered
        PC3.ToolTip.delay: Kirigami.Units.toolTipDelay
        Keys.onReturnPressed: clicked()
        Keys.onEnterPressed: clicked()

        background: CutRect {
            cut: full.cut
            color: sign.hovered || sign.down ? full.look.hover : "transparent"
            borderWidth: sign.visualFocus ? 1 : 0
            borderColor: acc.accent
        }
        contentItem: Item {
            Kirigami.Icon {
                readonly property int size: Math.round(full.unit * 1.1)
                anchors.centerIn: parent
                width: size
                height: size
                roundToIconSize: false
                isMask: true
                color: Kirigami.Theme.textColor
                source: Qt.resolvedUrl("../icons/" + sign.picture + ".svg")
            }
        }
    }

    // A pinned app: large icon over its name.
    component AppTile: QQC2.AbstractButton {
        id: tile

        required property int index
        required property var model
        property GridView view
        // Under a pinned icon "LibreOffice Writer" is "Writer" (Look.js); screen readers get the whole name.
        property bool shortName: false
        // Tells the grid when this name needs a second line: the grid's tiles are then all two lines tall.
        readonly property bool wraps: name.lineCount > 1
        onWrapsChanged: view.wrapped += wraps ? 1 : -1
        Component.onDestruction: if (wraps) view.wrapped -= 1

        width: view.cellWidth
        height: view.cellHeight
        hoverEnabled: true
        focusPolicy: Qt.NoFocus
        text: model.display
        Accessible.role: Accessible.ListItem
        Accessible.selected: view.activeFocus && view.currentIndex === index

        onClicked: full.launch(view.model, index)

        MouseArea {
            anchors.fill: parent
            acceptedButtons: Qt.RightButton
            onClicked: mouse => full.openPinMenu(tile, mouse.x, mouse.y, tile.model.favoriteId, tile.index, tile.view === pinnedView)
        }

        background: CutRect {
            anchors.fill: parent
            anchors.margins: 2
            cut: full.cut + 2
            color: (tile.hovered || (tile.view.activeFocus && tile.view.currentIndex === tile.index)) ? full.hoverBackground : "transparent"
            borderWidth: tile.view.activeFocus && tile.view.currentIndex === tile.index ? 1 : 0
            borderColor: acc.accent
        }

        contentItem: ColumnLayout {
            spacing: Kirigami.Units.smallSpacing
            Kirigami.Icon {
                Layout.topMargin: Kirigami.Units.smallSpacing * 2
                Layout.alignment: Qt.AlignHCenter
                Layout.preferredWidth: Kirigami.Units.iconSizes.large
                Layout.preferredHeight: Kirigami.Units.iconSizes.large
                source: tile.model.decoration
            }
            PC3.Label {
                id: name
                Layout.fillWidth: true
                Layout.leftMargin: 2
                Layout.rightMargin: 2
                text: tile.shortName ? Look.tileName(tile.model.display) : tile.model.display
                textFormat: Text.PlainText   // an app chooses its own name: no pictures or links in it
                horizontalAlignment: Text.AlignHCenter
                elide: Text.ElideRight
                maximumLineCount: 2
                // Whole words only: with large text "Documents" broke before its last letter. A word wider than
                // the tile is drawn a little smaller instead.
                wrapMode: Text.WordWrap
                fontSizeMode: Text.HorizontalFit
                minimumPointSize: Math.max(1, Math.floor(Kirigami.Theme.defaultFont.pointSize * 0.8))
            }
            Item {
                Layout.fillHeight: true
            }
        }
    }

    // An app or setting in a list: icon, name, what it is, and its key when it has one.
    component AppRow: QQC2.AbstractButton {
        id: row

        required property int index
        required property var model
        property Flickable view
        // What the row shows: the model's own row, or a result of the search (SearchList.qml).
        property var entry: model
        property bool marked: false
        property string keyHint: ""
        // The first result while typing: larger, because Enter opens it.
        property bool lead: false
        // In the A to Z list, with room for the letter in front.
        property bool inList: false
        property string letter: ""

        readonly property string details: entry.description ?? ""

        hoverEnabled: true
        focusPolicy: Qt.NoFocus
        text: entry.display ?? ""
        Accessible.role: Accessible.ListItem
        Accessible.description: details !== entry.display ? details : ""
        Accessible.selected: view.activeFocus && view.currentIndex === index

        onClicked: inList ? full.launch(view.model, index) : full.openResult(index)

        MouseArea {
            anchors.fill: parent
            acceptedButtons: Qt.RightButton
            onClicked: mouse => full.openPinMenu(row, mouse.x, mouse.y, row.entry.favoriteId, -1, false)
        }

        background: CutRect {
            cut: full.cut
            color: (row.hovered || row.marked || (row.view.activeFocus && row.view.currentIndex === row.index)) ? full.hoverBackground : "transparent"
            borderWidth: row.view.activeFocus && row.view.currentIndex === row.index ? 1 : 0
            borderColor: acc.accent
        }

        contentItem: RowLayout {
            spacing: Kirigami.Units.largeSpacing
            PC3.Label {
                visible: row.inList
                Layout.leftMargin: Kirigami.Units.largeSpacing
                Layout.preferredWidth: full.unit * 0.8
                text: row.letter
                font.weight: Font.DemiBold
                color: full.look.quiet
                Accessible.ignored: true
            }
            Kirigami.Icon {
                // Large and small icons share one centre line down the list of results.
                readonly property int size: row.lead ? Kirigami.Units.iconSizes.large : row.inList ? Kirigami.Units.iconSizes.medium
                    : Math.round((Kirigami.Units.iconSizes.medium + Kirigami.Units.iconSizes.large) / 2)
                readonly property int side: row.inList ? 0 : Math.round((Kirigami.Units.iconSizes.large - size) / 2)
                Layout.leftMargin: row.inList ? 0 : Kirigami.Units.largeSpacing * 2 + side
                Layout.rightMargin: side
                Layout.preferredWidth: size
                Layout.preferredHeight: size
                source: row.entry.decoration ?? ""
            }
            ColumnLayout {
                Layout.fillWidth: true
                spacing: 0
                PC3.Label {
                    Layout.fillWidth: true
                    text: row.entry.display ?? ""
                    textFormat: Text.PlainText
                    elide: Text.ElideRight
                    font.weight: row.lead ? Font.DemiBold : Font.Medium
                    font.pointSize: Kirigami.Theme.defaultFont.pointSize * (row.lead ? 1.3 : 1)
                }
                PC3.Label {
                    Layout.fillWidth: true
                    visible: text !== "" && text !== row.entry.display
                    text: row.details
                    textFormat: Text.PlainText
                    elide: Text.ElideRight
                    font.pointSize: Kirigami.Theme.defaultFont.pointSize * (row.lead ? 1 : 0.9)
                    color: full.look.quiet
                }
            }
            // The key that opens it: Enter for the first result, Ctrl+2 .. Ctrl+9 for the next.
            PC3.Label {
                visible: row.keyHint !== ""
                Layout.rightMargin: Kirigami.Units.largeSpacing
                text: row.keyHint
                font: Kirigami.Theme.smallFont
                opacity: 0.75
            }
        }
    }

    Component.onCompleted: {
        root.rootModel.refresh();
    }
}
