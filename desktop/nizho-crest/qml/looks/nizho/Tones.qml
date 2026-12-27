import QtQuick
import "menufile.js" as MenuFile

// The colours of the privacy dots, from the same file as the menu at the top right.
QtObject {
    id: tones
    property var shell
    readonly property var captures: {
        var dir = shell && shell.host && shell.host.menuDir ? shell.host.menuDir : ""
        if (!dir) return null
        try { return MenuFile.load(dir, "Captures.js") }
        catch (e) { console.warn("privacy: " + e); return null }
    }
    function tone(kind) { return captures ? captures.colour(kind, shell.look.face.hslLightness >= 0.5) : shell.look.ink }
}
