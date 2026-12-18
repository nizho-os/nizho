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
    readonly property bool charging: bat.hasInternalBatteries && stateName === "charging"


    fullRepresentation: DotFrame {
        DotTile {
            id: tile
            anchors.fill: parent
            kind: "w"

            Accessible.role: Accessible.StaticText
            Accessible.name: BatteryText.accessible(bat.hasInternalBatteries, root.stateName, bat.pluggedIn,
                                              bat.smoothedRemainingMsec, bat.percent, bat.chargeStopThreshold,
                                              i18n, i18np)

            Row {
                x: Dot.padding
                y: Dot.padding
                spacing: 4
                Text {
                    text: i18n("BATTERY")
                    color: tile.fg
                    font.family: Dot.labelFont
                    font.capitalization: Font.AllUppercase
                    font.pixelSize: Dot.captionSize
                    font.letterSpacing: 0.8
                }
                DotIcon {
                    visible: root.charging
                    name: "zap"
                    fg: tile.fg
                    implicitWidth: 12
                    implicitHeight: 12
                    width: 12
                    height: 12
                    y: -1
                }
            }

            DotNumber {
                visible: bat.hasInternalBatteries
                x: Dot.padding
                anchors.verticalCenter: parent.verticalCenter
                anchors.verticalCenterOffset: -2
                value: String(bat.percent)
                unit: "%"
                size: Dot.dotBig
                fg: tile.fg
            }

            Text {
                x: Dot.padding
                width: parent.width - Dot.padding * 2
                anchors.bottom: parent.bottom
                anchors.bottomMargin: Dot.padding
                text: BatteryText.status(bat.hasInternalBatteries, root.stateName, bat.pluggedIn,
                                   bat.smoothedRemainingMsec, bat.percent, bat.chargeStopThreshold, i18n)
                color: tile.fg
                font.family: Dot.labelFont
                font.capitalization: Font.AllUppercase
                font.pixelSize: Dot.captionSize
                wrapMode: Text.WordWrap
                maximumLineCount: 2
                elide: Text.ElideRight
            }
        }
    }
}
