// The Ribbon as it rests before it opens (time 0), for every picture given: Rest.qml -- REVEAL_DIR EMERALD W H IN OUT [IN OUT]...
import QtQuick
import QtQuick.Window

Window {
    id: win
    readonly property var args: Qt.application.arguments.slice(Qt.application.arguments.indexOf("--") + 1)
    property int job: 0
    width: Number(args[2]); height: Number(args[3])
    visible: true
    Image {
        id: picture
        anchors.fill: parent
        source: "file://" + win.args[4 + 2 * win.job]
        fillMode: Image.PreserveAspectCrop
        sourceSize: Qt.size(win.width, win.height)
        cache: false
        onStatusChanged: if (status === Image.Ready) settle.restart(); else if (status === Image.Error) { console.error("cannot read " + source); Qt.exit(1); }
    }
    Loader {
        id: reveal
        anchors.fill: parent
        Component.onCompleted: setSource("file://" + win.args[0] + "/NizhoReveal.qml", { sourceItem: picture, emerald: win.args[1] === "emerald" })
    }
    Timer {
        id: settle
        interval: 200
        onTriggered: {
            if (!reveal.item || !reveal.item.ready) { console.error("the reveal's shader does not run here"); Qt.exit(1); return; }
            reveal.grabToImage(function(r) {
                if (!r.saveToFile(win.args[5 + 2 * win.job])) { console.error("cannot write"); Qt.exit(1); return; }
                if (4 + 2 * (win.job + 1) >= win.args.length) Qt.exit(0); else win.job++;
            });
        }
    }
}
