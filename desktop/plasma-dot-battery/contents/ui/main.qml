// Dot battery: charge and time left, from the same source Plasma's own battery applet uses.
// No colour change at low charge; the number and the words say it.
import QtQuick
import org.kde.plasma.plasmoid
import org.kde.plasma.core as PlasmaCore
import org.kde.plasma.private.battery as Battery
import org.nizho.dot
import "text.js" as BatteryText

PlasmoidItem {
    id: root
    Plasmoid.backgroundHints: PlasmaCore.Types.NoBackground
    preferredRepresentation: fullRepresentation

    Battery.BatteryControlModel { id: bat }

    readonly property string stateName: {
        switch (bat.state) {
        case Battery.BatteryControlModel.Charging: return "charging"
        case Battery.BatteryControlModel.Discharging: return "discharging"
        case Battery.BatteryControlModel.FullyCharged: return "full"
        default: return "idle"
        }
    }

    fullRepresentation: DotFrame {
        DotTile {
            id: tile
            anchors.fill: parent
            kind: "w"

            Accessible.role: Accessible.StaticText
            Accessible.name: BatteryText.accessible(bat.hasInternalBatteries, root.stateName, bat.pluggedIn,
                                              bat.smoothedRemainingMsec, bat.percent, bat.chargeStopThreshold,
                                              i18n, i18np)

            // Rows of the wall's tile: the number is 84 tall at full size, 56 when "100" is fitted.
            readonly property var rows: Dot.cardRows(num.implicitHeight, Screen.devicePixelRatio)

            DotLabel {
                x: Dot.padding
                y: Dot.snap(Dot.capY, Screen.devicePixelRatio)
                text: i18n("BATTERY %")
                color: tile.sub
            }

            DotNumber {
                id: num
                x: Dot.padding
                y: tile.rows.numY
                value: bat.hasInternalBatteries ? String(bat.percent) : "--"
                maxWidth: parent.width - Dot.padding * 2
                fg: tile.fg
            }

            DotLabel {
                x: Dot.padding
                y: tile.rows.footY
                text: BatteryText.short(bat.hasInternalBatteries, root.stateName, bat.pluggedIn,
                                        bat.smoothedRemainingMsec, bat.percent, bat.chargeStopThreshold, i18n)
                color: tile.sub
            }
        }
    }
}
