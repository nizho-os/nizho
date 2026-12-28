// KWin script: tells two programs about the top edge of each output.
//   SetCovered(output, covered)  a fullscreen window covers it. Crest unmaps its tab there (it never
//     changes layer); the privacy dots leave the top bar, because it is covered. A window only
//     covers its output when it is on the current desktop and activity.
//   BarChanged(output, bottom)   how far down the top bar reaches, 0 while it is hidden or not there.
//     Crest puts its line and its tab there; the privacy dots move to the top middle at 0. This is
//     said here and not in the plugin beside it (desktop/kwin-crest-edge), so that the dots still
//     move when a new KWin does not load that plugin.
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

function isTopBar(w) {
    var g = w.frameGeometry;
    return w.dock && String(w.resourceClass) === "plasmashell" && w.output && g.y === w.output.geometry.y && g.width > g.height;
}

// Of several panels at one top edge a hidden one counts: a dot shown twice is better than none.
function barBottoms() {
    var bottoms = {};
    var list = workspace.windowList();
    for (var i = 0; i < list.length; i++) {
        var w = list[i];
        if (!isTopBar(w)) continue;
        var b = w.hidden ? 0 : Math.round(w.frameGeometry.height), had = bottoms[w.output.name];
        bottoms[w.output.name] = had === undefined ? b : Math.min(had, b);
    }
    return bottoms;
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
    var cov = coveredOutputs(), bars = barBottoms();
    var screens = workspace.screens;
    for (var i = 0; i < screens.length; i++) {
        var name = screens[i].name;
        say(t, "SetCovered", name, !!cov[name]);
        say(t, "BarChanged", name, (bars[name] || 0) | 0);   // | 0: a whole number on the bus, not a double
    }
}

function say(t, method, name, value) {
    var key = method + " " + name;
    if (t.last[key] === value) return;
    t.last[key] = value;
    callDBus(t.name, t.path, t.name, method, name, value);
}

function watch(w) {
    if (w.dock) {
        w.hiddenChanged.connect(update);
        w.frameGeometryChanged.connect(update);
    }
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
