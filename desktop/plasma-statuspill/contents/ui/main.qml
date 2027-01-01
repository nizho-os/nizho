/*
    The status pill: how many of nizhod's six privacy settings it last confirmed. Green only when all six are
    confirmed and the check is fresh (under 90 seconds old). Amber when some are not. Grey when nizhod cannot be
    read or its check is stale, and when there is no internet or a sign-in page waits: then it says that, as long as
    no setting needs attention. It never says a system is secure or verified, only what was checked.

    Clicking the pill opens a small panel with the same count, one segment and one row per setting, and a
    button to the Privacy Dashboard (design 2026-11-11).

    SPDX-License-Identifier: GPL-3.0-or-later
*/

import QtQuick
import QtQuick.Layouts
import QtQuick.Window
import org.kde.plasma.plasmoid
import org.kde.plasma.core as PlasmaCore
import org.kde.plasma.components as PlasmaComponents
import org.kde.plasma.plasma5support as P5Support
import org.kde.kirigami as Kirigami
import org.kde.plasma.workspace.dbus as DBus
import org.nizho.motion
import "Rows.js" as R
import "Captures.js" as C
import "Anchor.js" as A
import "Plate.js" as Plate

PlasmoidItem {
    id: root

    // The user's accent for the focus ring, re-read when the popup opens or the pill gains focus.
    Accent { id: acc }
    // Whether this bar hides, as chosen in Settings or with Crest's "Show top bar".
    BarChoice {}
    ClockMenu { applets: Plasmoid.containment?.applets ?? [] }
    onExpandedChanged: if (expanded) acc.refresh()
    preferredRepresentation: compactRepresentation
    Plasmoid.backgroundHints: PlasmaCore.Types.NoBackground
    toolTipMainText: label
    // Plasma's own tooltip is the only one: a second ToolTip over the dots stacked on top of it. Its second
    // line names who is capturing; empty when nobody is (otherwise Plasma shows metadata Description).
    toolTipSubText: captureTip
    // A program chooses the name it is called by there: tags in it are not to be drawn as tags.
    toolTipTextFormat: Text.PlainText

    readonly property var props: ["LastCheck"].concat(R.ROWS.map(function (r) { return r.prop })).concat(R.EXCEPTIONS)
    // Null when nizhod is not on the bus or any setting is missing from its answer.
    property var values: null
    // What the person chose; an older nizhod does not say, and then the values alone count.
    property var choices: []
    property double nowSecs: Date.now() / 1000
    readonly property double checkedAt: values ? Number(values.LastCheck) : 0
    readonly property bool stale: !values || checkedAt <= 0 || (nowSecs - checkedAt) > R.STALE_SECS
    // The state of each row as shown: nothing counts as in place when the check is missing or stale.
    readonly property var states: R.ROWS.map(function (r) {
        if (!values) return R.UNAVAILABLE
        if (stale) return "Not recently checked"
        return R.stateWith(r, values[r.prop], choices)
    })
    // What NetworkManager says about the internet. Said only beside a fresh check of the settings.
    Internet {
        id: internet
        dns: root.values ? String(root.values.DnsStatus) : ""
        onLook: root.readNizhod()
    }
    readonly property string net: stale ? "" : internet.kind
    readonly property string netWords: R.netWords(states, net, internet.dns)
    readonly property string singleOut: R.singleOut(R.judged(states, net, internet.dns))
    // "ok", "changed", "partial" or "none"
    readonly property string level: stale ? "none" : R.level(states)
    readonly property string exceptions: stale ? "" : R.exceptionsNote(values)
    readonly property string withExceptions: exceptions ? " · " + i18n(exceptions) : ""
    readonly property string label: !values ? i18n("Privacy status unavailable")
                                 : stale ? i18n("Privacy check is out of date")
                                 : netWords !== "" ? i18n(netWords)
                                 : level !== "partial" ? i18n("Privacy: %1", R.words(states)) + withExceptions
                                 : singleOut ? i18n("Privacy: %1 needs attention", singleOut) + withExceptions
                                 : i18n("Privacy: %1 of %2 settings in place, open to see which", R.count(states, s => s === R.CONFIGURED), states.length) + withExceptions
    readonly property string heading: !values ? i18n("Can't check right now")
                                   : stale ? i18n("Not recently checked")
                                   : netWords !== "" ? i18n(netWords)
                                   : i18n(R.words(states)) + withExceptions
    // For a screen reader the pill's name keeps saying what it is about.
    readonly property string spoken: netWords !== "" ? i18n("%1. Privacy: %2", i18n(netWords), i18n(R.words(states))) + withExceptions : label
    readonly property string ownNames: !values || stale ? "" : R.ownNames(choices)
    readonly property string note: !values ? i18n("The privacy service isn't answering. Nothing is shown as in place until it does.")
                                : (net !== "" ? i18n(R.netNote(net, internet.dns)) + " " : "")
                                + (netWords !== "" ? i18n(R.restWords(states, net, internet.dns)) + withExceptions + " " : "")
                                + (ownNames !== "" ? ownNames + " " : "")
                                + i18n("Checked %1. Covers only what is listed here.", R.ago(nowSecs - checkedAt))
    function colorFor(state) {
        return state === R.CONFIGURED ? Kirigami.Theme.positiveTextColor
             : R.isOut(state) ? Kirigami.Theme.neutralTextColor
             : Kirigami.Theme.disabledTextColor
    }
    // The mark of a changed setting: a hollow ring in a softer text colour.
    readonly property color ring: Qt.alpha(Kirigami.Theme.textColor, 0.65)
    readonly property real ringWidth: Math.round(1.5 * dpr) / dpr
    readonly property real dpr: root.Window.window ? root.Window.window.devicePixelRatio : 1   // not the screen's, see Hairline.qml
    readonly property bool ringed: level === "changed" && netWords === ""
    readonly property color dot: netWords !== "" ? Kirigami.Theme.disabledTextColor : level === "ok" ? Kirigami.Theme.positiveTextColor : level === "partial" ? Kirigami.Theme.neutralTextColor : Kirigami.Theme.disabledTextColor

    // nizhod's settings, read over D-Bus (no process is started). nizhod sends no change signals, so a timer asks again.
    readonly property int busType: Plasmoid.configuration.busFlag === "--user" ? DBus.BusType.Session : DBus.BusType.System
    DBus.Properties {
        id: nizhodProps
        busType: root.busType
        service: "org.nizho.nizhod"; path: "/org/nizho/nizhod"; iface: "org.nizho.nizhod"
        // Set here, not in a binding: a binding that reads the map through a function never updates (tested).
        onRefreshed: {
            root.choices = R.entries(properties.Settings)
            root.values = nizhodWatch.registered ? R.fromProps(properties, root.props) : null
        }
    }
    DBus.DBusServiceWatcher {
        id: nizhodWatch
        busType: root.busType
        watchedService: "org.nizho.nizhod"
        onRegisteredChanged: { if (!registered) root.values = null; root.readNizhod() }
    }
    function readNizhod() {
        if (nizhodWatch.registered) nizhodProps.updateAll()
        root.nowSecs = Date.now() / 1000
    }
    Timer { interval: 30000; running: true; repeat: true; triggeredOnStart: true; onTriggered: root.readNizhod() }
    // Who is using the camera, microphone or screen right now, from nizho-privacy-dots (read-only). The
    // dots show nothing when that service isn't running: absence is not "nobody is capturing".
    DBus.Properties {
        id: capProps
        busType: DBus.BusType.Session
        service: "org.nizho.PrivacyIndicator"; path: "/org/nizho/PrivacyIndicator"; iface: "org.nizho.PrivacyIndicator"
    }
    DBus.DBusServiceWatcher {
        id: capWatch
        busType: DBus.BusType.Session
        watchedService: "org.nizho.PrivacyIndicator"
        onRegisteredChanged: if (registered) capProps.updateAll()
    }
    readonly property var captures: capWatch.registered ? C.parse(String(capProps.properties.Captures || "[]")) : []
    readonly property var captureKinds: C.kindsActive(captures)
    readonly property string captureTip: C.tooltip(captures)
    // Which screen plays the run animation is decided by nizho-privacy-dots; each bar only asks if it is that one.
    // KDE's "Instant" animation speed (AnimationDurationFactor=0) gives longDuration 1, not 0 (measured in
    // plasmashell 6.8): Plasma keeps it at 1 ms. Treat 0 or 1 as reduced motion.
    readonly property bool reduceMotion: Kirigami.Units.longDuration <= 1
    readonly property string runScreen: capWatch.registered ? String(capProps.properties.RunScreen || "") : ""
    // Dot style: the marks are pixel icons, so the run animation (which lands on an 8 px dot) is off.
    readonly property bool dotStyle: Plasmoid.configuration.dotStyle === true
    readonly property int runInMs: Number(capProps.properties.RunInMs) || 320

    // Every program a widget starts goes through this helper: apps get a systemd unit of their own and print
    // nothing back, short commands are time-limited and their output capped (system/nizho-shell-run).
    readonly property string shellRun: "/usr/libexec/nizho-shell-run "
    P5Support.DataSource { id: launcher; engine: "executable"; onNewData: (s, d) => disconnectSource(s) }
    Timer { interval: 10000; running: true; repeat: true; onTriggered: root.nowSecs = Date.now() / 1000 }

    function openDashboard() {
        root.expanded = false
        launcher.connectSource(shellRun + "app org.nizho.dashboard")
    }

    compactRepresentation: Item {
        id: pill
        readonly property real h: Math.max(Kirigami.Units.gridUnit * 1.6, root.height)
        readonly property real capsuleW: txt.implicitWidth + Kirigami.Units.gridUnit * 2.4 + Kirigami.Units.smallSpacing
        readonly property real gap: 5
        Layout.minimumHeight: h; Layout.preferredHeight: h
        Layout.minimumWidth: capsuleW + dots.width
        Layout.preferredWidth: Layout.minimumWidth
        activeFocusOnTab: true
        onActiveFocusChanged: if (activeFocus) acc.refresh()
        Accessible.role: Accessible.Button; Accessible.name: root.spoken
        Accessible.description: root.captureTip
        Keys.onReturnPressed: root.expanded = !root.expanded
        Keys.onSpacePressed: root.expanded = !root.expanded

        Item {   // the pill itself: only this part opens the panel
            id: capsule
            // A 36px bar leaves a widget 22px: the pill keeps its 28 and stands past that, as far above as below.
            y: Math.round((pill.height - height) / 2)
            width: pill.capsuleW; height: pill.h
            Rectangle {
                anchors.centerIn: parent; width: parent.width; height: Math.min(Math.max(28, parent.height - 4), Kirigami.Units.gridUnit * 1.9); radius: height / 2
                color: Plate.fill(Kirigami.Theme.textColor, ma.containsMouse || pill.activeFocus || root.expanded, 0.36, 0.14)
                border.color: pill.activeFocus ? acc.accent : Plate.edge(Kirigami.Theme.textColor)
                Row {
                    anchors.centerIn: parent; spacing: Kirigami.Units.smallSpacing * 2
                    Rectangle { width: Math.round(Kirigami.Units.smallSpacing * 2.2); height: width; radius: width / 2; color: root.ringed ? "transparent" : root.dot; anchors.verticalCenter: parent.verticalCenter
                        border { width: root.ringed ? root.ringWidth : 0; color: root.ring; pixelAligned: false } }
                    Text { id: txt; text: root.label; color: Kirigami.Theme.textColor; font: Kirigami.Theme.defaultFont; anchors.verticalCenter: parent.verticalCenter }
                }
            }
            MouseArea { id: ma; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor; onClicked: root.expanded = !root.expanded }
        }

        // Where the dot row ends, told to nizho-privacy-dots so the run animation lands on it. The pill's right
        // edge stays put while it grows (a spacer sits left of the search box), so repeats are just skipped.
        property bool anchorOk: false   // the detector accepted our last anchor
        readonly property bool runsHere: anchorOk && !root.reduceMotion && !root.dotStyle && root.runScreen !== "" && root.runScreen === Screen.name
        property string lastAnchor: ""
        property string anchoredScreen: ""
        function clearAnchor(screen) {
            DBus.SessionBus.asyncCall({
                service: "org.nizho.PrivacyIndicator", path: "/org/nizho/PrivacyIndicator", iface: "org.nizho.PrivacyIndicator",
                member: "ClearAnchor", arguments: [new DBus.string(screen)], signature: "(s)"
            })
        }
        function sendAnchor() {
            const w = pill.Window.window
            if (!capWatch.registered || !w) return
            const p = pill.mapToItem(null, pill.width, pill.height / 2)
            const a = A.args(Screen.name, p.x, p.y, w.width, w.height, !root.reduceMotion && !root.dotStyle)
            const k = A.key(a)
            if (a === null || k === lastAnchor) return
            lastAnchor = k
            // Moved to another screen: let the old screen's corner dots return.
            if (anchoredScreen !== "" && anchoredScreen !== a[0]) clearAnchor(anchoredScreen)
            anchoredScreen = a[0]
            DBus.SessionBus.asyncCall({
                service: "org.nizho.PrivacyIndicator", path: "/org/nizho/PrivacyIndicator", iface: "org.nizho.PrivacyIndicator",
                member: "SetAnchor",
                arguments: [new DBus.string(a[0]), new DBus.int32(a[1]), new DBus.int32(a[2]), new DBus.int32(a[3]), new DBus.bool(a[4])],
                signature: "(siiib)"
            }, function () { pill.anchorOk = true }, function () { pill.anchorOk = false; pill.lastAnchor = "" })
        }
        Timer { id: anchorTimer; interval: 50; onTriggered: pill.sendAnchor() }
        Component.onCompleted: anchorTimer.restart()
        Component.onDestruction: if (anchoredScreen !== "") clearAnchor(anchoredScreen)
        onWidthChanged: anchorTimer.restart()
        Screen.onNameChanged: anchorTimer.restart()
        Connections { target: pill.Window.window; function onWidthChanged() { anchorTimer.restart() } function onHeightChanged() { anchorTimer.restart() } }
        Connections { target: root; function onReduceMotionChanged() { anchorTimer.restart() } function onCapturesChanged() { anchorTimer.restart() } }
        Connections {
            target: capWatch
            function onRegisteredChanged() { if (capWatch.registered) pill.lastAnchor = ""; anchorTimer.restart() }
        }

        // Capture dots: a hairline, then one dot per kind in use (camera, microphone, screen). Hover only; a
        // click does nothing. The last text is kept while the dots fade out.
        Item {
            id: dots
            property string tip: ""
            readonly property bool anyVisible: camDot.held || micDot.held || scrDot.held
            readonly property real fullW: pill.gap + 1 + pill.gap + row.implicitWidth
            readonly property real targetW: anyVisible ? fullW : 0
            x: capsule.width; y: capsule.y; height: pill.h
            width: widthSpring.value
            visible: anyVisible
            clip: true
            // The dot area opens and closes with the Standard spring: a change in mid-flight keeps its speed.
            // Reduced motion: it jumps (the dots themselves still fade).
            Spring {
                id: widthSpring
                reduced: root.reduceMotion
                Component.onCompleted: snapTo(dots.targetW)
            }
            onTargetWChanged: widthSpring.go(targetW, "standard")
            Component.onCompleted: dots.tip = root.captureTip
            Connections {
                target: root
                function onCaptureTipChanged() { if (root.captureKinds.length > 0) dots.tip = root.captureTip }
            }
            Accessible.role: Accessible.StaticText
            Accessible.name: tip
            Hairline {
                x: pill.gap; upright: true; height: Kirigami.Units.gridUnit * 0.9; anchors.verticalCenter: parent.verticalCenter
                color: Qt.rgba(Kirigami.Theme.textColor.r, Kirigami.Theme.textColor.g, Kirigami.Theme.textColor.b, 0.25)
            }
            Row {
                id: row
                x: pill.gap + 1 + pill.gap; spacing: 5; anchors.verticalCenter: parent.verticalCenter
                CaptureDot { id: camDot; kind: "camera"; iconMode: root.dotStyle; shown: root.captureKinds.indexOf("camera") >= 0; runsHere: pill.runsHere; runInMs: root.runInMs }
                CaptureDot { id: micDot; kind: "microphone"; iconMode: root.dotStyle; shown: root.captureKinds.indexOf("microphone") >= 0; runsHere: pill.runsHere; runInMs: root.runInMs }
                CaptureDot { id: scrDot; kind: "screen"; iconMode: root.dotStyle; shown: root.captureKinds.indexOf("screen") >= 0; runsHere: pill.runsHere; runInMs: root.runInMs }
            }
        }
    }

    fullRepresentation: ColumnLayout {
        // The rows can't take the focus, so what the popup shows is said once when it opens. The button holds the focus.
        Connections {
            target: root
            function onExpandedChanged() { if (root.expanded) tell.ask() }
        }
        Component.onCompleted: if (root.expanded) tell.ask()
        Timer {
            id: tell
            interval: 300
            // Asks nizhod and reads the clock first: just after sleep both are from before it.
            function ask() { root.readNizhod(); restart() }
            onTriggered: {
                dashboard.forceActiveFocus(Qt.PopupFocusReason)
                const rows = R.ROWS.map((row, i) => row.name + ": " + root.states[i])
                dashboard.Accessible.announce([root.heading, root.note].concat(rows).map(t => String(t).replace(/\.$/, "")).join(". "), Accessible.Polite)
            }
        }
        Layout.preferredWidth: Kirigami.Units.gridUnit * 22
        Layout.minimumWidth: Kirigami.Units.gridUnit * 18
        spacing: Kirigami.Units.largeSpacing

        Text {
            Layout.fillWidth: true
            text: root.heading
            color: Kirigami.Theme.textColor
            font.family: "Noto Serif"
            font.pixelSize: Kirigami.Units.gridUnit * 1.4
            wrapMode: Text.WordWrap
            Accessible.role: Accessible.Heading
        }
        RowLayout {   // one segment per setting: a count, never a score
            Layout.fillWidth: true
            spacing: Kirigami.Units.smallSpacing
            Repeater {
                model: root.states
                delegate: Rectangle {
                    required property string modelData
                    Layout.fillWidth: true
                    implicitHeight: Math.round(Kirigami.Units.smallSpacing * 1.5)
                    radius: height / 2
                    border { width: R.hasRing(modelData) ? root.ringWidth : 0; color: root.ring; pixelAligned: false }
                    color: R.hasRing(modelData) ? "transparent" : modelData === R.CONFIGURED ? Kirigami.Theme.positiveTextColor
                         : R.isOut(modelData) ? Kirigami.Theme.neutralTextColor
                         : Qt.rgba(Kirigami.Theme.textColor.r, Kirigami.Theme.textColor.g, Kirigami.Theme.textColor.b, 0.15)
                }
            }
        }
        Text {
            Layout.fillWidth: true
            text: root.note
            color: Kirigami.Theme.disabledTextColor
            font: Kirigami.Theme.smallFont
            wrapMode: Text.WordWrap
        }
        ColumnLayout {
            Layout.fillWidth: true
            spacing: 0
            Repeater {
                model: R.ROWS.length
                delegate: ColumnLayout {
                    required property int index
                    Layout.fillWidth: true
                    spacing: 0
                    Kirigami.Separator { Layout.fillWidth: true }
                    RowLayout {
                        Layout.fillWidth: true
                        Layout.topMargin: Kirigami.Units.smallSpacing * 2
                        Layout.bottomMargin: Kirigami.Units.smallSpacing * 2
                        Accessible.role: Accessible.StaticText
                        Accessible.name: R.ROWS[index].name + ": " + root.states[index]
                        Text {
                            Layout.fillWidth: true
                            text: R.ROWS[index].name
                            color: Kirigami.Theme.textColor
                            font: Kirigami.Theme.defaultFont
                            elide: Text.ElideRight
                        }
                        Kirigami.Icon {
                            visible: root.states[index] === R.CONFIGURED
                            source: "checkmark-symbolic"
                            color: Kirigami.Theme.positiveTextColor
                            implicitWidth: Kirigami.Units.iconSizes.small; implicitHeight: implicitWidth
                        }
                        Rectangle {
                            visible: R.hasRing(root.states[index])
                            implicitWidth: Math.round(Kirigami.Units.iconSizes.small * 0.6); implicitHeight: implicitWidth; radius: width / 2
                            color: "transparent"
                            border { width: root.ringWidth; color: root.ring; pixelAligned: false }
                        }
                        Text {
                            text: root.states[index]
                            color: root.states[index] === R.CONFIGURED || R.hasRing(root.states[index]) ? Kirigami.Theme.textColor : root.colorFor(root.states[index])
                            font: Kirigami.Theme.smallFont
                        }
                    }
                }
            }
            Kirigami.Separator { Layout.fillWidth: true }
        }
        PlasmaComponents.Button {
            id: dashboard
            Layout.fillWidth: true
            Keys.onReturnPressed: clicked()
            Keys.onEnterPressed: clicked()
            text: i18n("Open Privacy settings")
            icon.name: "security-high-symbolic"
            onClicked: root.openDashboard()
        }
    }
}
