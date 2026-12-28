// Whether the Ribbon opens on this desktop: in either of Nizho's two pictures of it, the one that changes
// through the day and Emerald Waves.
.pragma library

// How long the Ribbon takes to open, in seconds. Every timing is a share of this, and the safety
// cut-off is half a second longer.
var REVEAL_SECONDS = 2.6

function wanted(config, view, animationDuration, software) {
    return !!config && !!view && view.visible
        && config.NizhoReveal === true
        && config.FillMode === 2                 // scaled and cropped, what the strands are drawn for
        && String(config.Image).indexOf("/wallpapers/Nizho-Ribbon/") >= 0
        && animationDuration > 1                 // animations off in Plasma: nothing moves
        && !software
}

// Emerald Waves has two strands and light above them, the day's Ribbon four strands, also at night.
function emerald(image) {
    return /emerald(-waves\.avif)?$/.test(String(image));
}

// True on every screen of the first desktop after the computer started. The note is taken when it is
// first read, so Plasma restarting later does not play again; a screen connected after the opening
// gets the plain wallpaper.
var first = null

function firstDesktop(settings) {
    if (first === null) {
        first = String(settings.value("play", "false")) === "true";
        if (first) {
            settings.setValue("play", "false");
            settings.sync();
        }
    }
    return first;
}

function opened() {
    first = false;
}
