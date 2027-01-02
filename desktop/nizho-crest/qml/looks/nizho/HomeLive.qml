import QtQuick
import "Icons.js" as Icons

// At the strip's right end, only while it is so: what uses the microphone or camera, or that the screen is shared or
// recorded, from what the privacy dots say. A click opens the Privacy page.
Button {
    id: live
    property real most: 400
    readonly property var media: shell.media
    readonly property var here: media && media.uses && media.uses.uses ? media.uses.uses.filter(function (u) { return u.to === 0 }) : []
    readonly property bool hidden: !!media && !!media.hidden
    readonly property string why: hidden ? media.hiddenWhy || "shared" : ""
    function has(kind) { return here.some(function (u) { return u.kind === kind }) }
    readonly property bool mic: has("microphone")
    readonly property bool camera: has("camera")
    readonly property string what: mic && camera ? "camera and microphone" : camera ? "camera" : "microphone"
    // one program's name, or none when there are several, when the program gave it itself or while the screen is shared
    readonly property string who: {
        var names = here.filter(function (u) { return u.kind !== "screen" }).map(function (u) { return u.own ? "" : u.name })
        return names.length > 0 && names.every(function (n) { return n === names[0] }) ? names[0] : ""
    }
    readonly property string words: why === "shared" ? (mic || camera ? "Screen shared or recorded, " + what + " in use" : "The screen is shared or recorded")
        : why === "off" ? "The camera and microphone dots aren't running" : why !== "" ? "Can't tell if the screen is shared"
        : !mic && !camera ? "" : who !== "" ? who + " uses the " + what : "The " + what + (mic && camera ? " are" : " is") + " in use"
    Tones { id: tones; shell: live.shell }
    function s(v) { return Math.round(v * shell.dpr) / shell.dpr }
    visible: words !== ""
    onActivated: shell.showPage(shell.look.pages.findIndex(function (p) { return p.id === "privacy" }))
    // where the strip has no room for the words, the sign alone; a screen reader still hears them
    readonly property bool fits: Math.ceil(ruler.advanceWidth) + 44 <= most
    width: s(fits ? Math.ceil(ruler.advanceWidth) + 44 : 34); height: s(30)
    label: words
    TextMetrics { id: ruler; text: live.words; font.pixelSize: 13; font.weight: Font.Medium }
    Icon {
        shell: live.shell
        x: live.s(8); y: live.s(6); size: 18
        path: Icons.kinds[live.why === "shared" ? "screen" : live.why !== "" ? "screen" : live.camera && !live.mic ? "camera" : "microphone"]
        color: live.why === "off" || live.why === "unread" ? live.look.ink2 : live.why !== "shared" && live.camera && !live.mic ? tones.tone("camera") : live.look.live
    }
    Text {
        visible: live.fits
        x: live.s(34); y: live.s(15 - height / 2); width: live.s(parent.width - x - 8)
        textFormat: Text.PlainText
        elide: Text.ElideMiddle
        text: live.words
        color: live.look.ink
        font.pixelSize: 13
        font.weight: Font.Medium
        Accessible.ignored: true
    }
}
