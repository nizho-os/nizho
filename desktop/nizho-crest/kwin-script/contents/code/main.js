// KWin script: tells two programs which outputs are covered by a fullscreen window, by calling
// SetCovered(output, covered). Crest unmaps its tab there (it never changes layer). The privacy dots
// show the camera, microphone and screen dots in the corner there, because the top bar is covered.
// A window only covers its output when it is on the current desktop and activity.
var targets = [
    { name: "org.nizho.Crest", path: "/Crest", owner: "", last: {} },
    { name: "org.nizho.PrivacyIndicator", path: "/org/nizho/PrivacyIndicator", owner: "", last: {} }
];

function forget() {
    targets.forEach(function (t) { t.last = {}; });
}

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
// each name. A new owner (Crest restarted) has not been told anything: forget what was sent.
function checkOwners() {
    targets.forEach(function (t) {
        callDBus("org.freedesktop.DBus", "/org/freedesktop/DBus", "org.freedesktop.DBus", "GetNameOwner",
                 t.name, function (o) {
            if (o && o !== t.owner) {
                t.owner = o;
                t.last = {};
                send(t);
            }
        });
    });
}

function update() {
    checkOwners();
    targets.forEach(send);
}

function send(t) {
    var cov = coveredOutputs();
    var screens = workspace.screens;
    for (var i = 0; i < screens.length; i++) {
        var name = screens[i].name, c = !!cov[name];
        if (t.last[name] === c) continue;
        t.last[name] = c;
        callDBus(t.name, t.path, t.name, "SetCovered", name, c);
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
workspace.windowActivated.connect(function () { forget(); update(); });
workspace.currentDesktopChanged.connect(update);
workspace.currentActivityChanged.connect(update);
workspace.screensChanged.connect(function () { forget(); update(); });
update();
