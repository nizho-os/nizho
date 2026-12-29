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
import "Match.js" as Match

Item {
    id: full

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
    // What the search list shows: the results whose name or the line under it starts with each typed
    // word (Match.js). Plasma's own matching also finds spelling slips and hidden keywords.
    KItemModels.KSortFilterProxyModel {
        id: searchShown
        sourceModel: full.searchModel
        filterRowCallback: (row, parent) => {
            const m = full.searchModel;
            const i = m.index(row, 0, parent);
            return Match.shown(searchField.text, m.data(i, Qt.DisplayRole), m.data(i, Qt.UserRole + 1));
        }
    }

    // An icon and two lines of name; the icons of a row stay level when only one name wraps.
    readonly property int tileHeight: Kirigami.Units.iconSizes.large + Kirigami.Units.smallSpacing * 5
        + Math.ceil(tileFont.lineSpacing) * 2
    FontMetrics { id: tileFont; font: Kirigami.Theme.defaultFont }

    // Highlights, tiles and fields share the popups' cut corners (CutRect).
    readonly property real cut: Math.round(Kirigami.Units.smallSpacing * 1.5)
    readonly property color hoverBackground: Qt.alpha(Kirigami.Theme.textColor, 0.06)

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
                searchField.forceActiveFocus();
                acc.refresh();
            }
        }
    }

    function launch(model, index) {
        if (!model || index < 0) {
            return;
        }
        if (model === searchShown) {
            model = full.searchModel;
            index = searchShown.mapToSource(searchShown.index(index, 0)).row;
            if (!model || index < 0) {
                return;
            }
        }
        model.trigger(index, "", null);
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
            implicitHeight: Math.round(full.unit * 2.4)

            CutRect {
                anchors.fill: parent
                cut: full.cut
                color: Qt.alpha(Kirigami.Theme.textColor, 0.04)
                borderWidth: 1
                borderColor: searchField.activeFocus ? acc.accent
                    : Qt.alpha(Kirigami.Theme.textColor, 0.18)
            }

            PlasmaExtras.SearchField {
                id: searchField

                anchors.fill: parent
                placeholderText: i18nc("@info:placeholder", "Search apps and settings")
                // Plasma's default placeholder measured 3.4:1; this keeps it clearly a hint but readable.
                placeholderTextColor: Qt.alpha(Kirigami.Theme.textColor, 0.72)
                focus: true
                background: null
                // Without Plasma's frame there are no frame margins, so keep a
                // gap between the search icon and the text.
                leftPadding: effectiveHorizontalAlignment === TextInput.AlignRight
                    ? Kirigami.Units.largeSpacing : _iconWidth + Kirigami.Units.largeSpacing
                rightPadding: effectiveHorizontalAlignment === TextInput.AlignRight
                    ? _iconWidth + Kirigami.Units.largeSpacing : Kirigami.Units.largeSpacing

                // A sum is not sent to the search: only "=" text is worked out, here.
                onTextChanged: {
                    root.runnerModel.query = text.startsWith("=") ? "" : text;
                    searchShown.invalidateFilter();
                }

                function openResult(n) {
                    if (full.searching && n < searchView.count) {
                        full.launch(searchShown, n);
                    }
                }

                Keys.onDownPressed: full.searching ? full.focusFirst(searchView) : full.focusFirst(pinnedView)
                Keys.onReturnPressed: openResult(0)
                Keys.onEnterPressed: openResult(0)
                // Ctrl+1 .. Ctrl+9 open that result (plain digits are part of what you type).
                Keys.onPressed: event => {
                    if ((event.modifiers & Qt.ControlModifier) && event.key >= Qt.Key_1 && event.key <= Qt.Key_9) {
                        openResult(event.key - Qt.Key_1);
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
                model: searchShown
                Accessible.name: i18nc("@label", "Results")
                Accessible.role: Accessible.List
                PC3.ScrollBar.vertical: PC3.ScrollBar { id: searchBar }

                Keys.onReturnPressed: full.launch(model, currentIndex)
                Keys.onEnterPressed: full.launch(model, currentIndex)
                Keys.onUpPressed: event => {
                    if (currentIndex <= 0) {
                        searchField.forceActiveFocus();
                    } else {
                        event.accepted = false;
                    }
                }

                delegate: AppRow {
                    view: searchView
                    // Enter in the search field opens the first result, so it is marked while typing.
                    lead: index === 0
                    marked: lead && searchField.activeFocus
                    width: searchView.width - searchView.leftMargin - searchView.rightMargin
                    height: lead ? searchView.leadHeight : searchView.rowHeight
                    keyHint: lead ? i18nc("@info pressing Enter opens this app", "Enter opens")
                        : index < 9 ? i18nc("@info keyboard shortcut, %1 is a digit", "Ctrl+%1", index + 1) : ""
                }

                PlasmaExtras.PlaceholderMessage {
                    anchors.centerIn: parent
                    width: parent.width - full.unit * 4
                    visible: full.searching && !root.runnerModel.querying && searchView.count === 0 && !sumRow.visible
                    text: i18nc("@info:status", "No app or setting by that name")
                }
            }

            Kirigami.Separator {
                visible: !sumRow.visible
                Layout.fillWidth: true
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
            Kirigami.Separator {
                Layout.fillWidth: true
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
        PC3.ScrollView {
            id: scroller

            visible: !full.searching
            Layout.fillWidth: true
            Layout.fillHeight: true
            PC3.ScrollBar.horizontal.policy: PC3.ScrollBar.AlwaysOff

            ColumnLayout {
                width: scroller.availableWidth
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
                    Layout.fillWidth: true
                    Layout.preferredHeight: Math.max(1, Math.ceil(count / columns)) * cellHeight
                    interactive: false
                    leftMargin: Kirigami.Units.largeSpacing
                    rightMargin: Kirigami.Units.largeSpacing
                    cellWidth: Math.floor((width - leftMargin - rightMargin) / columns)
                    cellHeight: full.tileHeight
                    keyNavigationWraps: false
                    activeFocusOnTab: true
                    model: root.rootModel.favoritesModel
                    Accessible.name: i18nc("@label", "Pinned apps")
                    Accessible.role: Accessible.List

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
                        text: i18nc("@action:button forget the recent apps", "Clear")
                        PC3.ToolTip.text: i18nc("@info:tooltip", "Forget which apps you opened recently")
                        PC3.ToolTip.visible: hovered
                        PC3.ToolTip.delay: Kirigami.Units.toolTipDelay
                        onClicked: root.recentModel.trigger(0, "_kicker_forgetAll", null)
                    }
                }
                GridView {
                    id: recentView

                    visible: Plasmoid.configuration.showRecent && count > 0
                    interactive: false
                    Layout.fillWidth: true
                    Layout.preferredHeight: visible ? cellHeight : 0
                    leftMargin: Kirigami.Units.largeSpacing
                    rightMargin: Kirigami.Units.largeSpacing
                    cellWidth: Math.floor((width - leftMargin - rightMargin) / 6)
                    cellHeight: full.tileHeight
                    activeFocusOnTab: true
                    keyNavigationWraps: false
                    model: root.recentModel
                    Accessible.name: i18nc("@label", "Recent apps")
                    Accessible.role: Accessible.List
                    // One row of six is shown.
                    onCurrentIndexChanged: if (currentIndex > 5) currentIndex = 5
                    Keys.onReturnPressed: full.launch(model, currentIndex)
                    Keys.onEnterPressed: full.launch(model, currentIndex)
                    delegate: AppTile {
                        view: recentView
                    }
                }

                Kirigami.Separator {
                    Layout.fillWidth: true
                    Layout.leftMargin: Kirigami.Units.largeSpacing * 2
                    Layout.rightMargin: Kirigami.Units.largeSpacing * 2
                    Layout.topMargin: Kirigami.Units.smallSpacing
                    Layout.bottomMargin: Kirigami.Units.smallSpacing
                }

                RowLayout {
                    Layout.fillWidth: true
                    Layout.leftMargin: Kirigami.Units.largeSpacing * 2
                    Layout.rightMargin: Kirigami.Units.largeSpacing
                    PC3.Label {
                        Layout.fillWidth: true
                        text: i18nc("@title", "All apps")
                        font.weight: Font.DemiBold
                        Accessible.role: Accessible.Heading
                    }
                    // Grid or A-Z: a choice, remembered (people asked for both; launcher research).
                    PC3.ToolButton {
                        text: i18nc("@action:button show all apps as a grid", "Grid")
                        checkable: true
                        checked: full.asGrid
                        onClicked: Plasmoid.configuration.allAppsAsGrid = true
                        Keys.onReturnPressed: clicked()
                        Keys.onEnterPressed: clicked()
                    }
                    PC3.ToolButton {
                        text: i18nc("@action:button show all apps as an alphabetical list", "A–Z")
                        checkable: true
                        checked: !full.asGrid
                        onClicked: Plasmoid.configuration.allAppsAsGrid = false
                        Keys.onReturnPressed: clicked()
                        Keys.onEnterPressed: clicked()
                    }
                }

                // A to Z in two columns, read down the first and then down the second. The letter sits
                // beside the first app of its letter, so letters take no rows of their own.
                GridView {
                    id: allList

                    readonly property int rows: Math.max(1, Math.ceil(count / 2))
                    visible: !full.asGrid
                    Layout.fillWidth: true
                    Layout.preferredHeight: rows * cellHeight
                    interactive: false
                    flow: GridView.FlowTopToBottom
                    leftMargin: Kirigami.Units.largeSpacing
                    cellWidth: Math.floor((width - leftMargin - Kirigami.Units.largeSpacing) / 2)
                    cellHeight: Math.round(full.unit * 2.5)
                    keyNavigationWraps: false
                    activeFocusOnTab: true
                    model: full.allAppsModel
                    Accessible.name: i18nc("@label", "All apps")
                    Accessible.role: Accessible.List

                    Keys.onReturnPressed: full.launch(model, currentIndex)
                    Keys.onEnterPressed: full.launch(model, currentIndex)
                    // The list sits in a scroll view, so keep the current row in sight.
                    onCurrentItemChanged: if (currentItem && activeFocus) scroller.contentItem.contentY =
                        Math.max(0, Math.min(currentItem.mapToItem(scroller.contentItem.contentItem, 0, 0).y - full.unit * 4,
                                             scroller.contentItem.contentHeight - scroller.height))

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

                    visible: full.asGrid
                    Layout.fillWidth: true
                    Layout.preferredHeight: Math.max(1, Math.ceil(count / 6)) * cellHeight
                    interactive: false
                    leftMargin: Kirigami.Units.largeSpacing
                    rightMargin: Kirigami.Units.largeSpacing
                    cellWidth: Math.floor((width - leftMargin - rightMargin) / 6)
                    cellHeight: full.tileHeight
                    activeFocusOnTab: true
                    keyNavigationWraps: false
                    model: full.allAppsModel
                    Accessible.name: i18nc("@label", "All apps")
                    Accessible.role: Accessible.List
                    Keys.onReturnPressed: full.launch(model, currentIndex)
                    Keys.onEnterPressed: full.launch(model, currentIndex)
                    onCurrentItemChanged: if (currentItem && activeFocus) scroller.contentItem.contentY =
                        Math.max(0, Math.min(currentItem.mapToItem(scroller.contentItem.contentItem, 0, 0).y - full.unit * 4,
                                             scroller.contentItem.contentHeight - scroller.height))
                    delegate: AppTile {
                        view: allGrid
                    }
                }
            }
        }

        Kirigami.Separator {
            visible: !full.searching
            Layout.fillWidth: true
        }

        RowLayout {
            visible: !full.searching
            Layout.fillWidth: true
            Layout.margins: Kirigami.Units.largeSpacing
            Layout.leftMargin: Kirigami.Units.largeSpacing * 2
            Layout.topMargin: Kirigami.Units.smallSpacing
            Layout.bottomMargin: Kirigami.Units.smallSpacing
            spacing: Kirigami.Units.largeSpacing

            // The account picture, only when there is one. No placeholder disc with a letter.
            Kirigami.ShadowedImage {
                id: face
                Layout.preferredWidth: Math.round(full.unit * 1.8)
                Layout.preferredHeight: Layout.preferredWidth
                source: kuser.faceIconUrl
                radius: width / 2
                fillMode: Image.PreserveAspectCrop
                visible: status === Image.Ready
                Accessible.ignored: true
            }

            PC3.Label {
                text: kuser.fullName || kuser.loginName
                textFormat: Text.PlainText
                elide: Text.ElideRight
                Layout.maximumWidth: full.unit * 14
            }

            Item {
                Layout.fillWidth: true
            }

            PC3.ToolButton {
                visible: session.canLock
                icon.name: "system-lock-screen"
                display: PC3.AbstractButton.IconOnly
                text: i18nc("@action:button", "Lock")
                PC3.ToolTip.text: text
                PC3.ToolTip.visible: hovered
                PC3.ToolTip.delay: Kirigami.Units.toolTipDelay
                onClicked: {
                    root.expanded = false;
                    session.lock();
                }
            }
            PC3.ToolButton {
                visible: session.canLogout
                icon.name: "system-log-out"
                display: PC3.AbstractButton.IconOnly
                text: i18nc("@action:button", "Log Out")
                PC3.ToolTip.text: text
                PC3.ToolTip.visible: hovered
                PC3.ToolTip.delay: Kirigami.Units.toolTipDelay
                onClicked: {
                    root.expanded = false;
                    session.requestLogout();
                }
            }
            PC3.ToolButton {
                visible: session.canReboot
                icon.name: "system-reboot"
                display: PC3.AbstractButton.IconOnly
                text: i18nc("@action:button", "Restart")
                PC3.ToolTip.text: text
                PC3.ToolTip.visible: hovered
                PC3.ToolTip.delay: Kirigami.Units.toolTipDelay
                onClicked: {
                    root.expanded = false;
                    session.requestReboot();
                }
            }
            PC3.ToolButton {
                visible: session.canShutdown
                icon.name: "system-shutdown"
                display: PC3.AbstractButton.IconOnly
                text: i18nc("@action:button", "Shut Down")
                PC3.ToolTip.text: text
                PC3.ToolTip.visible: hovered
                PC3.ToolTip.delay: Kirigami.Units.toolTipDelay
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

    // A pinned app: large icon over its name.
    component AppTile: QQC2.AbstractButton {
        id: tile

        required property int index
        required property var model
        property GridView view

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
                Layout.fillWidth: true
                Layout.leftMargin: Kirigami.Units.smallSpacing
                Layout.rightMargin: Kirigami.Units.smallSpacing
                text: tile.model.display
                textFormat: Text.PlainText   // an app chooses its own name: no pictures or links in it
                horizontalAlignment: Text.AlignHCenter
                elide: Text.ElideRight
                maximumLineCount: 2
                wrapMode: Text.Wrap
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
        property bool marked: false
        property string keyHint: ""
        // The first result while typing: larger, because Enter opens it.
        property bool lead: false
        // In the A to Z list, with room for the letter in front.
        property bool inList: false
        property string letter: ""

        readonly property string details: model.description ?? ""

        hoverEnabled: true
        focusPolicy: Qt.NoFocus
        text: model.display
        Accessible.role: Accessible.ListItem
        Accessible.description: details !== model.display ? details : ""
        Accessible.selected: view.activeFocus && view.currentIndex === index

        onClicked: full.launch(view.model, index)

        MouseArea {
            anchors.fill: parent
            acceptedButtons: Qt.RightButton
            onClicked: mouse => full.openPinMenu(row, mouse.x, mouse.y, row.model.favoriteId, -1, false)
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
                opacity: 0.75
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
                source: row.model.decoration
            }
            ColumnLayout {
                Layout.fillWidth: true
                spacing: 0
                PC3.Label {
                    Layout.fillWidth: true
                    text: row.model.display
                    textFormat: Text.PlainText
                    elide: Text.ElideRight
                    font.weight: row.lead ? Font.DemiBold : Font.Medium
                    font.pointSize: Kirigami.Theme.defaultFont.pointSize * (row.lead ? 1.3 : 1)
                }
                PC3.Label {
                    Layout.fillWidth: true
                    visible: text !== "" && text !== row.model.display
                    text: row.details
                    textFormat: Text.PlainText
                    elide: Text.ElideRight
                    font: row.lead ? Kirigami.Theme.defaultFont : Kirigami.Theme.smallFont
                    opacity: 0.75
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
