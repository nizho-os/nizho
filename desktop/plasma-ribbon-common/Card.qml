// The card of a Ribbon widget: 160 x 160 (small), 336 x 160 (medium) or 336 x 336 (large) with radius 20 and a
// 1 px edge. Content is laid out at that size in whole pixels and scaled only by a whole number, so edges and
// text stay on whole device pixels; extra space stays transparent.
import QtQuick
import QtQuick.Layouts
import "Ribbon.js" as Ribbon

Item {
    id: card

    // Plasma mirrors its widgets in a language written from the right. A card is one drawing, so it stays as it is.
    LayoutMirroring.enabled: false
    LayoutMirroring.childrenInherit: true

    // "S", "M" or "L".
    property string size: "S"
    property bool dark: false
    // An app has the focus: take the wallpaper tint (hue in degrees; the default wallpaper's when not given).
    property bool recede: false
    property var hue
    // Shows the card's focus ring: set by a view that takes keyboard focus as a whole.
    property bool focusRing: activeFocus

    readonly property var t: Ribbon.tokens(dark, recede, hue)
    // The scale of the window: Screen.devicePixelRatio is a whole number on Wayland (2 on a screen at 125 %).
    readonly property real dpr: Window.window ? Window.window.devicePixelRatio : 1
    readonly property int baseW: size === "S" ? 160 : 336
    readonly property int baseH: size === "L" ? 336 : 160
    readonly property int s: Math.max(1, Math.floor(Math.min(width / baseW, height / baseH)))
    readonly property bool hovered: hover.hovered
    default property alias content: canvas.data

    // A logical length or position moved to the nearest whole device pixel.
    function px(v) { return Math.round(v * dpr) / dpr }

    // On a small card "10:51" and "PM" don't fit side by side in the large size; "9:41 PM" and "22:51" do.
    function wideTime(time, ampm) { return ampm !== "" && !longHalf(ampm) && time.length > 4 }
    // A language's words for AM and PM that are too long to stand beside the time: they go above it.
    function longHalf(ampm) { return ampm.length > 4 }

    implicitWidth: baseW
    implicitHeight: baseH
    Layout.preferredWidth: baseW
    Layout.preferredHeight: baseH
    Layout.minimumWidth: baseW
    Layout.minimumHeight: baseH

    Item {
        id: canvas
        objectName: "canvas"
        width: card.baseW
        height: card.baseH
        transformOrigin: Item.TopLeft
        x: card.px((card.width - card.baseW * card.s) / 2)
        y: card.px((card.height - card.baseH * card.s) / 2)
        scale: card.s

        HoverHandler { id: hover }

        // Keyboard focus: a 2 px ring, 2 px outside the card.
        Rectangle {
            objectName: "focusRing"
            visible: card.focusRing
            anchors.fill: parent
            anchors.margins: -card.px(4)
            radius: Ribbon.radius + 4
            color: "transparent"
            border.width: card.px(2)
            border.color: card.t.focus
        }
        Rectangle {
            objectName: "body"
            anchors.fill: parent
            radius: Ribbon.radius
            color: card.t.sf
            border.width: card.px(Ribbon.edgeWidth)
            border.color: card.hovered ? card.t.edgeh : card.t.edge
        }
    }
}
