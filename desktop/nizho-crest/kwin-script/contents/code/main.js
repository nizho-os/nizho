// KWin script: tells Crest which outputs are covered by a fullscreen window, so Crest unmaps its
// tab there (it never changes layer). Calls org.nizho.Crest /Crest SetCovered(output, covered).
// A window only covers its output when it is on the current desktop and activity.
var last = {};

function onCurrent(w) {
    var onDesktop = w.onAllDesktops || w.desktops.indexOf(workspace.currentDesktop) >= 0;
    var onActivity = !w.activities || w.activities.length === 0 || w.activities.indexOf(workspace.currentActivity) >= 0;
    return onDesktop && onActivity;
}

function coveredOutputs() {
    var cov = {};
    var list = workspace.windowList();
    for (var i = 0; i < list.length; i++) {
        var w = list[i];
        if (w.fullScreen && !w.minimized && w.output && onCurrent(w)) cov[w.output.name] = true;
    }
    return cov;
}

// KWin scripts cannot subscribe to NameOwnerChanged, so every update also asks the bus who owns
// Crest's name. A new owner (Crest restarted) has not been told anything: forget what was sent.
var owner = "";
function checkOwner() {
    callDBus("org.freedesktop.DBus", "/org/freedesktop/DBus", "org.freedesktop.DBus", "GetNameOwner",
             "org.nizho.Crest", function (o) {
        if (o && o !== owner) {
            owner = o;
            last = {};
            send();
        }
    });
}

function update() {
    checkOwner();
    send();
}

function send() {
    var cov = coveredOutputs();
    var screens = workspace.screens;
    for (var i = 0; i < screens.length; i++) {
        var name = screens[i].name, c = !!cov[name];
        if (last[name] === c) continue;
        last[name] = c;
        callDBus("org.nizho.Crest", "/Crest", "org.nizho.Crest", "SetCovered", name, c);
    }
}

function watch(w) {
    w.fullScreenChanged.connect(update);
    w.minimizedChanged.connect(update);
    w.outputChanged.connect(update);
    w.desktopsChanged.connect(update);
    w.activitiesChanged.connect(update);
}

workspace.windowList().forEach(watch);
workspace.windowAdded.connect(function (w) { watch(w); update(); });
workspace.windowRemoved.connect(update);
workspace.windowActivated.connect(function () { last = {}; update(); });
workspace.currentDesktopChanged.connect(update);
workspace.currentActivityChanged.connect(update);
workspace.screensChanged.connect(function () { last = {}; update(); });
update();
