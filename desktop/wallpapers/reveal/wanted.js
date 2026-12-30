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

// What keeps the Ribbon from opening here, in a word for the journal. Never the picture's name.
function missing(config, view, animationDuration, software) {
    return !config ? "no settings"
        : config.NizhoReveal !== true ? "switched off"
        : String(config.Image).indexOf("/wallpapers/Nizho-Ribbon/") < 0 ? "another wallpaper"
        : config.FillMode !== 2 ? "another way to fill the screen"
        : !(animationDuration > 1) ? "animations off"
        : software ? "drawn without the graphics card"
        : !view || !view.visible ? "the wallpaper is not ready"
        : !loaded(view) ? "the picture is not decoded"
        : ""
}

// The wallpaper has decoded its picture and holds it: before that it is on screen with nothing in it.
// 1 is Image.Ready; a view that says nothing about it counts as there.
function loaded(view) {
    return !!view && view.visible && (view.status === undefined || view.status === 1)
}

// True on every screen of the first desktop after the computer started. The note is taken when it is
// first read, so Plasma restarting later does not play again; a screen connected after the opening
// gets the plain wallpaper.
var first = null
var note = ""       // what the note said when it was read: "play", "not first", "no note"

function firstDesktop(settings) {
    if (first === null) {
        var said = settings.value("play");
        note = said === undefined || said === null ? "no note" : String(said) === "true" ? "play" : "not first";
        first = note === "play";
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

// The journal's line. how: an outcome of NizhoRevealState, or what the note said. Times in ms since this
// desktop began; picture < 0: no frame with the picture was shown.
function line(how, lacks, picture, now) {
    var why = {
        "opened": "opened",
        "busy": "not opened: the desktop stayed busy after the picture was there",
        "late": "not opened: no picture on screen in time" + (lacks ? " (" + lacks + ")" : ""),
        "stopped": "not opened: stopped" + (lacks ? " (" + lacks + ")" : ""),
        "stalled": "ended by the cut-off: the opening did not report its end",
        "broken": "not opened: the shader does not run here",
        "not first": "not opened: not the first desktop since the computer started",
        "no note": "not opened: the start left no note (nizho-start.ini)"
    }[how] || "not opened: " + how;
    if (!(now > 0))
        return "nizho-reveal: " + why;
    return "nizho-reveal: " + why + "; picture " + (picture < 0 ? "never" : "after " + Math.round(picture) + " ms")
        + ", ended after " + Math.round(now) + " ms";
}
