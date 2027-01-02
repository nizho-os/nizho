import QtQuick

// A quiet area with an edge of one device pixel: for what has no picture of its own.
Item {
    id: plate
    property var shell
    property color fill: shell.look.blend(0.05)
    property color edge: shell.look.hair
    readonly property real px: 1 / shell.dpr
    Box { dpr: plate.shell.dpr; small: plate.shell.small; width: plate.width; height: plate.height; color: plate.edge }
    Box { dpr: plate.shell.dpr; small: plate.shell.small; x: plate.px; y: plate.px; width: plate.width - 2 * plate.px; height: plate.height - 2 * plate.px; color: plate.fill }
}
