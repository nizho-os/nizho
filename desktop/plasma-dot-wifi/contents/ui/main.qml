// Dot Wi-Fi: whether Wi-Fi is on and connected, as NetworkManager reports it, on a 1 x 1 tile with the Wi-Fi icon. Read
// only. The network name is shown only when "Show the network name" is switched on in the settings, and then not while
// the screen is shared or nobody can tell: the rule for media titles (CaptureSource.qml), as in the Ribbon.
// States: OFF, NOT CONNECTED, NO WI-FI ADAPTER, CONNECTING, and UNKNOWN when NetworkManager does not answer.
// It follows NetworkManager's change signals; nothing polls.
import QtQuick
import org.kde.plasma.plasmoid
import org.kde.plasma.core as PlasmaCore
import org.kde.plasma.networkmanagement as PlasmaNM
import org.kde.kitemmodels as KItemModels
import org.nizho.dot
import org.nizho.widgets as Widgets
import "text.js" as Wifi

PlasmoidItem {
    id: root
    Plasmoid.backgroundHints: PlasmaCore.Types.NoBackground
    preferredRepresentation: fullRepresentation

    Widgets.CaptureSource { id: capture }
    PlasmaNM.NetworkModel { id: nmModel }
    PlasmaNM.EnabledConnections { id: enabledConnections }
    PlasmaNM.AvailableDevices { id: devices }

    // The model filtered to wireless connections that are active or being activated.
    KItemModels.KSortFilterProxyModel {
        id: wireless
        sourceModel: nmModel
        filterRowCallback: function (row, parent) {
            var ix = sourceModel.index(row, 0, parent)
            var roles = sourceModel.KItemModels.KRoleNames
            var state = sourceModel.data(ix, roles.role("ConnectionState"))
            return sourceModel.data(ix, roles.role("Type")) === PlasmaNM.Enums.Wireless
                && (state === PlasmaNM.Enums.Activated || state === PlasmaNM.Enums.Activating)
        }
    }

    // The first such connection, read again whenever the filtered model changes.
    property var connection: null
    function refresh() {
        var m = wireless
        if (m.count < 1) {
            root.connection = null
            return
        }
        var roles = m.KItemModels.KRoleNames
        var ix = m.index(0, 0)
        root.connection = {
            ssid: Widgets.MediaMath.clean(m.data(ix, roles.role("Ssid"))),
            name: Widgets.MediaMath.clean(m.data(ix, roles.role("Name"))),
            activating: m.data(ix, roles.role("ConnectionState")) === PlasmaNM.Enums.Activating
        }
    }
    Component.onCompleted: refresh()
    Connections {
        target: wireless
        function onDataChanged() { root.refresh() }
        function onModelReset() { root.refresh() }
        function onRowsInserted() { root.refresh() }
        function onRowsRemoved() { root.refresh() }
        function onLayoutChanged() { root.refresh() }
    }

    readonly property bool showName: Wifi.mayName(Plasmoid.configuration.showName, capture.titlesHidden)
    readonly property string netState: Wifi.state(devices.wirelessDeviceAvailable, enabledConnections.wirelessEnabled, connection)

    fullRepresentation: DotFrame {
        DotTile {
            id: tile
            anchors.fill: parent
            kind: "w"

            Accessible.role: Accessible.StaticText
            Accessible.name: Wifi.accessible(root.netState, root.connection, root.showName, i18n)

            DotLabel {
                id: cap
                x: Dot.padding
                y: Dot.snap(Dot.capY, tile.dpr)
                text: i18n("WI-FI")
                color: tile.sub
            }

            // The foot sits on the wall's foot row; a second line (for example NOT CONNECTED) moves it up one line so
            // nothing runs past the tile. The icon keeps clear of it.
            readonly property real lineHeight: foot.lineCells * foot.unit
            readonly property real footTop: Dot.snap(Dot.cardRows(icon.height, tile.dpr).footY - (foot.lines.length - 1) * lineHeight, tile.dpr)

            // The icon is 24 cells of whole device pixels, a little over 48 px at 125 %: it is placed by its own height.
            DotIcon {
                id: icon
                x: Dot.padding
                y: Dot.snap(Math.min(Dot.cardRows(icon.height, tile.dpr).numY, tile.footTop - icon.height - 4), tile.dpr)
                name: "wifi"
                fg: Wifi.lit(root.netState) ? tile.fg : tile.sub
            }

            DotLabel {
                id: foot
                x: Dot.padding
                y: tile.footTop
                width: parent.width - Dot.padding * 2
                text: Wifi.foot(root.netState, root.connection, root.showName, i18n)
                color: tile.sub
                wrapMode: Text.WordWrap
                maximumLineCount: 2
                elide: Text.ElideRight
            }
        }
    }
}
