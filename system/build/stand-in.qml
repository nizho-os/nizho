// Stands where one of Nizho's widgets was, in a version of Nizho that had to be built without it (nizho-part). The
// widget keeps its place and its settings, and is back with the version that has it again.
import QtQuick
import org.kde.kirigami as Kirigami
import org.kde.plasma.plasmoid

PlasmoidItem {
    preferredRepresentation: fullRepresentation

    fullRepresentation: Item {
        readonly property string words: i18n("This widget is not in this version of Nizho.")
        Accessible.role: Accessible.StaticText
        Accessible.name: words

        Text {
            anchors.fill: parent
            anchors.margins: Kirigami.Units.largeSpacing
            horizontalAlignment: Text.AlignHCenter
            verticalAlignment: Text.AlignVCenter
            wrapMode: Text.WordWrap
            elide: Text.ElideRight
            font: Kirigami.Theme.defaultFont
            color: Kirigami.Theme.textColor
            text: parent.words
        }
    }
}
