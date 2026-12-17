// A Dot icon: a Phosphor glyph from /usr/share/nizho/dot-glyphs, painted in the tile's text colour.
import QtQuick
import org.kde.kirigami as Kirigami

Kirigami.Icon {
    id: icon

    property string name
    property color fg: Kirigami.Theme.textColor

    implicitWidth: 22
    implicitHeight: 22
    source: name.length > 0 ? "file:///usr/share/nizho/dot-glyphs/" + name + ".svg" : ""
    isMask: true
    color: fg
}
