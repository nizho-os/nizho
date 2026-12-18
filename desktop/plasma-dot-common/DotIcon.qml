// A Dot icon: a pixelarticons glyph (24 x 24 grid) from /usr/share/nizho/dot-glyphs, painted in the tile's text colour.
// Inside a DotFrame the glyph is drawn at the scaled size and scaled back by the same factor, so it stays
// sharp when the frame scales the tile up.
import QtQuick
import QtQuick.Effects
import org.kde.kirigami as Kirigami

Item {
    id: icon

    property string name
    property color fg: Kirigami.Theme.textColor
    // The DotFrame this icon sits in, found once the icon is created.
    property Item frame: null
    readonly property real renderScale: frame ? Math.max(1, Math.min(frame.s, 6)) : 1

    // 24 is one glyph pixel per device pixel; 12 and 48 keep every glyph pixel a whole number of pixels too.
    implicitWidth: 24
    implicitHeight: 24

    Component.onCompleted: {
        var p = icon.parent
        while (p) {
            if (p.isDotFrame === true) {
                icon.frame = p
                break
            }
            p = p.parent
        }
    }

    // Kirigami.Icon snaps its picture to the standard icon sizes (22, 32, 48, 64, 128), which blurs a glyph
    // that is scaled by an exact factor, so the glyph is rasterised here at its exact size and tinted.
    Image {
        id: glyph
        width: icon.width * icon.renderScale
        height: icon.height * icon.renderScale
        scale: 1 / icon.renderScale
        transformOrigin: Item.TopLeft
        visible: false
        smooth: false
        mipmap: false
        sourceSize: Qt.size(width * Screen.devicePixelRatio, height * Screen.devicePixelRatio)
        source: icon.name.length > 0 ? "file:///usr/share/nizho/dot-glyphs/" + icon.name + ".svg" : ""
    }
    MultiEffect {
        width: glyph.width
        height: glyph.height
        scale: glyph.scale
        transformOrigin: Item.TopLeft
        source: glyph
        colorization: 1.0
        colorizationColor: icon.fg
    }
}
