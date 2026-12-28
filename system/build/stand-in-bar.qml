// Stands where the top bar's menu was, in a version of Nizho that had to be built without it (nizho-part). It takes no
// room; KDE's own icons are in the bar meanwhile (nizho-layout.js).
import QtQuick
import org.kde.plasma.core as PlasmaCore
import org.kde.plasma.plasmoid

PlasmoidItem {
    Plasmoid.status: PlasmaCore.Types.HiddenStatus
    preferredRepresentation: fullRepresentation
    fullRepresentation: Item {}
}
