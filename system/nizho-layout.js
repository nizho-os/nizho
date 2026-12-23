// Nizho desktop layout for KDE Plasma — evokes the Nizho design:
//   • a slim top bar (launcher + clock + spaces + system tray) on every screen
//   • the dock at the bottom is Crystal Dock, started separately
//   • the Nizho launcher (org.nizho.launcher, desktop/plasma-launcher/), a popup
//     from the top-left button
// Applied once on first login: new desktops get it from the Nizho global
// theme, older ones from nizho-plasma-firstrun via evaluateScript. nizho-panels
// runs it again at every login and when a screen is added, with
// nizhoKeepPanels set, to add a bar to a screen that doesn't have one yet.
// JS strings use single quotes so the whole script can be passed inside a
// double-quoted shell argument.

var keepPanels = typeof nizhoKeepPanels !== 'undefined';

// The desktop on a screen, or null. Plasma's own desktopForScreen() wraps whatever it finds, and a
// plasmashell crash seen at first login ended in that wrapping (Containment::corona(), called from
// desktopForScreen()), so look in the plain list of desktops instead: it only ever answers a
// desktop that exists, or nothing.
function desktopOnScreen(screen) {
    var all = desktops();
    for (var i = 0; i < all.length; i++) {
        if (all[i].screen == screen) {
            return all[i];
        }
    }
    return null;
}

// The object that holds a tray's entries: the tray itself on Plasma 6.7,
// a separate containment named by SystrayContainmentId on older versions.
function trayItems(tray) {
    tray.currentConfigGroup = [];
    var id = tray.readConfig('SystrayContainmentId', '');
    return id !== '' ? desktopById(id) : tray;
}

// --- Top bar ----------------------------------------------------------------
// launcher | wordmark | spacer | search | status pill | spaces | tray | clock
// Plasma will not make a panel thinner than a minimum it works out from the font size
// (about two grid units): asking for 28 gives the minimum, not 28, and a test session with
// large fallback fonts showed 48. So this is a request, and the bar's real height follows the
// font. Setting a height above the minimum (64) does work.
// Tray entries that quick settings (org.nizho.quicksettings) also offers.
var QS_COVERS = ['org.kde.plasma.volume', 'org.kde.plasma.networkmanagement',
    'org.kde.plasma.brightness', 'org.kde.plasma.bluetooth'];
// The capture dots show who is using the camera or microphone, so the microphone's own tray icon (plasma-pa's
// status notifier, whose Id is plasmashell_microphone) waits under the arrow.
var PRIVACY_TRAY_HIDDEN = ['plasmashell_microphone'];

var BAR_HEIGHT = 36;   // room for the round search button and the status pill
var OLD_BAR_HEIGHT = 34;

// The spaces switcher: the virtual desktops as a hairline ridge, one peak per desktop with the
// current one marked, a click switches. It hides itself while there is only one desktop.
function addSpaces(bar) {
    return bar.addWidget('org.nizho.spaces');
}

// The clock sits at the right end: date and time on one line, kept apart by two spaces.
function addClock(bar) {
    var clock = bar.addWidget('org.kde.plasma.digitalclock');
    // Day/month names follow the locale; 12/24-hour is left at the locale default.
    clock.currentConfigGroup = ['Appearance'];
    clock.writeConfig('showDate', true);
    clock.writeConfig('dateDisplayFormat', 1);  // beside the time
    clock.writeConfig('dateFormat', 'custom');
    // The trailing space keeps the date and time apart: on a bar attached to the
    // screen edge Plasma's clock otherwise draws them touching ('Oct05:49').
    clock.writeConfig('customDateFormat', 'ddd d MMM  ');
    // The bar's own size, not the big stock clock.
    clock.writeConfig('autoFontAndSize', false);
    clock.writeConfig('fontSize', 12);
    // Plasma's own update (migrate_font_weights.js) gives a new clock its weight, but a home switched
    // from ArkaOS already lists that update as done, so the clock drew light grey (VM, 21 Dec).
    clock.writeConfig('fontWeight', 400);
    return clock;
}

function addBar(screen, launcher) {
    var bar = new Panel;
    bar.screen = screen;
    bar.location = 'top';
    bar.height = BAR_HEIGHT;
    try { bar.floating = false; } catch (e) {}  // flat bar on the screen edge; the dock floats
    bar.addWidget(launcher);
    bar.addWidget('org.nizho.brand');
    bar.addWidget('org.kde.plasma.panelspacer');
    bar.addWidget('org.nizho.search');
    bar.addWidget('org.nizho.statuspill');
    bar.addWidget('org.nizho.quicksettings');
    addSpaces(bar);
    var tray = bar.addWidget('org.kde.plasma.systemtray');
    // Leave out tray entries a new account doesn't need: KDE Connect (off by
    // default, see Containerfile), Weather (offers to set up a weather service)
    // and Vaults. All can be switched back on in the tray's settings.
    // knownItems lists them as already seen, so Plasma doesn't add them back.
    var trayBox = trayItems(tray);
    if (trayBox) {
        var shown = ['org.kde.kscreen', 'org.kde.plasma.battery',
            'org.kde.plasma.bluetooth', 'org.kde.plasma.brightness',
            'org.kde.plasma.clipboard', 'org.kde.plasma.devicenotifier', 'org.kde.plasma.keyboardindicator',
            'org.kde.plasma.keyboardlayout', 'org.kde.plasma.manage-inputmethod',
            'org.kde.plasma.mediacontroller', 'org.kde.plasma.networkmanagement',
            'org.kde.plasma.notifications', 'org.kde.plasma.printmanager', 'org.kde.plasma.volume'];
        trayBox.currentConfigGroup = ['General'];
        trayBox.writeConfig('extraItems', shown);
        // Quick settings covers these, so their icons wait under the tray's arrow instead of showing twice.
        // They stay loaded: the volume and brightness keys and their pop-ups keep working.
        trayBox.writeConfig('hiddenItems', QS_COVERS.concat(PRIVACY_TRAY_HIDDEN));
        // KDE's camera and microphone tray icons are left out because the capture dots next to the status
        // pill say the same thing. The camera indicator stays in knownItems so Plasma doesn't add it back.
        trayBox.writeConfig('knownItems',
            shown.concat(['org.kde.kdeconnect', 'org.kde.plasma.vault', 'org.kde.plasma.weather',
                'org.kde.plasma.cameraindicator']));
    }
    addClock(bar);
    return bar;
}

// A bar on another screen uses the launcher the account already has on its
// bars, so an account that kept KDE's menu gets the same one everywhere.
var launchers = ['org.nizho.launcher', 'org.kde.plasma.kickerdash',
    'org.kde.plasma.kickoff', 'org.kde.plasma.kicker'];
var launcher = 'org.nizho.launcher';
var all = panels();
for (var i = 0; keepPanels && i < all.length; i++) {
    var found = all[i].widgets().filter(function (w) { return launchers.indexOf(w.type) >= 0; });
    if (all[i].location == 'top' && found.length > 0) {
        launcher = found[0].type;
        break;
    }
}

// Each screen gets a bar once. The screen's desktop remembers it, so a bar
// someone removes from a screen is not added back.
var made = [];
for (var s = 0; s < screenCount; s++) {
    var desk = desktopOnScreen(s);
    if (!desk) {
        continue;
    }
    desk.currentConfigGroup = ['General'];
    if (keepPanels && desk.readConfig('nizhoTopBar', '') == 'added') {
        continue;
    }
    var hasBar = keepPanels && all.some(function (p) { return p.screen == s && p.location == 'top'; });
    if (!hasBar) {
        made.push(addBar(s, launcher).id);
    }
    desk.currentConfigGroup = ['General'];
    desk.writeConfig('nizhoTopBar', 'added');
}

// --- Bars made before the 28px bar with spaces ----------------------------------
// Once per screen: a top bar still at the old 34px becomes 28px (a height the
// user chose themselves is left alone), and a bar without a spaces switcher gets
// one just before the tray. The screen's desktop remembers it was done, so a
// switcher the user removes afterwards stays removed.
for (var m = 0; keepPanels && m < all.length; m++) {
    var old = all[m];
    var oldDesk = desktopOnScreen(old.screen);
    if (old.location != 'top' || !oldDesk) {
        continue;
    }
    oldDesk.currentConfigGroup = ['General'];
    if (oldDesk.readConfig('nizhoBarV2', '') == 'done') {
        continue;
    }
    if (old.height == OLD_BAR_HEIGHT) {
        old.height = BAR_HEIGHT;
    }
    var items = old.widgets();
    var hasSpaces = items.some(function (w) { return w.type == 'org.kde.plasma.pager' || w.type == 'org.nizho.spaces'; });
    if (!hasSpaces) {
        var added = addSpaces(old);
        var trayItem = items.filter(function (w) { return w.type == 'org.kde.plasma.systemtray'; })[0];
        try { if (trayItem) { added.index = trayItem.index; } } catch (e) {}
    }
    oldDesk.currentConfigGroup = ['General'];
    oldDesk.writeConfig('nizhoBarV2', 'done');
}
// A bar made just now already has it. (This marks it on the first run too: otherwise the next run
// would take the bar for an old one and add these widgets a second time.)
for (var n = 0; n < screenCount; n++) {
    var madeDesk = desktopOnScreen(n);
    if (madeDesk) {
        madeDesk.currentConfigGroup = ['General'];
        madeDesk.writeConfig('nizhoBarV2', 'done');
    }
}

// --- Bars made before the wordmark, search and status pill ------------------------
// Once per screen: an existing bar gets the wordmark after the launcher, the search button and the status
// pill before the spaces switcher, and its clock moves to the right end. Anything the user already
// removed, moved or added is kept, and a widget they remove later stays removed (the screen's desktop
// remembers this was done).
function indexOfType(bar, type) {
    var w = bar.widgets();
    for (var k = 0; k < w.length; k++) { if (w[k].type == type) { return k; } }
    return -1;
}
for (var q = 0; keepPanels && q < all.length; q++) {
    var bar3 = all[q];
    var deskQ = desktopOnScreen(bar3.screen);
    if (bar3.location != 'top' || !deskQ) {
        continue;
    }
    deskQ.currentConfigGroup = ['General'];
    if (deskQ.readConfig('nizhoBarV3', '') == 'done') {
        continue;
    }
    var types3 = bar3.widgets().map(function (w) { return w.type; });
    if (types3.indexOf('org.kde.plasma.systemtray') < 0) {
        continue;   // not one of ours
    }
    if (bar3.height < BAR_HEIGHT) { bar3.height = BAR_HEIGHT; }
    var li = -1;
    for (var m3 = 0; m3 < launchers.length && li < 0; m3++) { li = indexOfType(bar3, launchers[m3]); }
    if (indexOfType(bar3, 'org.nizho.brand') < 0) {
        var brand = bar3.addWidget('org.nizho.brand');
        try { brand.index = li + 1; } catch (e) {}
    }
    var anchorAt = indexOfType(bar3, 'org.nizho.spaces');
    if (anchorAt < 0) { anchorAt = indexOfType(bar3, 'org.kde.plasma.pager'); }
    if (anchorAt < 0) { anchorAt = indexOfType(bar3, 'org.kde.plasma.systemtray'); }
    if (indexOfType(bar3, 'org.nizho.search') < 0) {
        var sb = bar3.addWidget('org.nizho.search');
        try { sb.index = anchorAt; } catch (e) {}
    }
    if (indexOfType(bar3, 'org.nizho.statuspill') < 0) {
        var pill = bar3.addWidget('org.nizho.statuspill');
        try { pill.index = anchorAt + 1; } catch (e) {}
    }
    // One flexible spacer is enough now that the clock leaves the middle.
    var sp = bar3.widgets().filter(function (w) { return w.type == 'org.kde.plasma.panelspacer'; });
    for (var z = 1; z < sp.length; z++) { sp[z].remove(); }
    var clockAt = indexOfType(bar3, 'org.kde.plasma.digitalclock');
    if (clockAt >= 0) { try { bar3.widgets()[clockAt].index = bar3.widgets().length - 1; } catch (e) {} }
    deskQ.currentConfigGroup = ['General'];
    deskQ.writeConfig('nizhoBarV3', 'done');
}
// A bar made just now already has them.
for (var n3 = 0; n3 < screenCount; n3++) {
    var madeDesk3 = desktopOnScreen(n3);
    if (madeDesk3) {
        madeDesk3.currentConfigGroup = ['General'];
        madeDesk3.writeConfig('nizhoBarV3', 'done');
    }
}

// --- Bars made before quick settings ------------------------------------------------
// Once per screen: an existing bar gets the quick-settings button right after the status pill. A user who
// removes it later keeps it removed (the screen's desktop remembers this was done).
for (var q4 = 0; keepPanels && q4 < all.length; q4++) {
    var bar4 = all[q4];
    var desk4 = desktopOnScreen(bar4.screen);
    if (bar4.location != 'top' || !desk4) {
        continue;
    }
    desk4.currentConfigGroup = ['General'];
    if (desk4.readConfig('nizhoBarV4', '') == 'done') {
        continue;
    }
    var pillAt = indexOfType(bar4, 'org.nizho.statuspill');
    if (pillAt >= 0 && indexOfType(bar4, 'org.nizho.quicksettings') < 0) {
        var qs = bar4.addWidget('org.nizho.quicksettings');
        try { qs.index = pillAt + 1; } catch (e) {}
    }
    desk4.currentConfigGroup = ['General'];
    desk4.writeConfig('nizhoBarV4', 'done');
}
for (var n4 = 0; n4 < screenCount; n4++) {
    var madeDesk4 = desktopOnScreen(n4);
    if (madeDesk4) {
        madeDesk4.currentConfigGroup = ['General'];
        madeDesk4.writeConfig('nizhoBarV4', 'done');
    }
}

// --- Trays made before quick settings hid its duplicates ---------------------------
// Once per screen: the four entries quick settings covers move under the tray's arrow. A user who shows
// one again keeps it shown (the screen's desktop remembers this was done).
for (var q5 = 0; keepPanels && q5 < all.length; q5++) {
    var bar5 = all[q5];
    var desk5 = desktopOnScreen(bar5.screen);
    if (bar5.location != 'top' || !desk5) {
        continue;
    }
    desk5.currentConfigGroup = ['General'];
    if (desk5.readConfig('nizhoBarV5', '') == 'done') {
        continue;
    }
    if (indexOfType(bar5, 'org.nizho.quicksettings') >= 0) {
        bar5.widgets().filter(function (w) { return w.type == 'org.kde.plasma.systemtray'; }).forEach(function (tray5) {
            var box5 = trayItems(tray5);
            if (!box5) { return; }
            box5.currentConfigGroup = ['General'];
            var hidden5 = box5.readConfig('hiddenItems', []);
            if (typeof hidden5 == 'string') { hidden5 = hidden5 ? hidden5.split(',') : []; }
            QS_COVERS.forEach(function (id) { if (hidden5.indexOf(id) < 0) { hidden5.push(id); } });
            box5.writeConfig('hiddenItems', hidden5);
        });
    }
    desk5.currentConfigGroup = ['General'];
    desk5.writeConfig('nizhoBarV5', 'done');
}
for (var n5 = 0; n5 < screenCount; n5++) {
    var madeDesk5 = desktopOnScreen(n5);
    if (madeDesk5) {
        madeDesk5.currentConfigGroup = ['General'];
        madeDesk5.writeConfig('nizhoBarV5', 'done');
    }
}

// --- Trays made before the capture dots replaced KDE's camera and microphone icons ---
// Once per screen: the camera indicator leaves the tray and the microphone icon moves under the arrow. A user
// who shows either again keeps it shown (the screen's desktop remembers this was done).
for (var q6 = 0; keepPanels && q6 < all.length; q6++) {
    var bar6 = all[q6];
    var desk6 = desktopOnScreen(bar6.screen);
    if (bar6.location != 'top' || !desk6) {
        continue;
    }
    desk6.currentConfigGroup = ['General'];
    if (desk6.readConfig('nizhoBarV6', '') == 'done') {
        continue;
    }
    if (indexOfType(bar6, 'org.nizho.statuspill') >= 0) {
        bar6.widgets().filter(function (w) { return w.type == 'org.kde.plasma.systemtray'; }).forEach(function (tray6) {
            var box6 = trayItems(tray6);
            if (!box6) { return; }
            box6.currentConfigGroup = ['General'];
            var extra6 = box6.readConfig('extraItems', []);
            if (typeof extra6 == 'string') { extra6 = extra6 ? extra6.split(',') : []; }
            extra6 = extra6.filter(function (id) { return id != 'org.kde.plasma.cameraindicator'; });
            box6.writeConfig('extraItems', extra6);
            var hidden6 = box6.readConfig('hiddenItems', []);
            if (typeof hidden6 == 'string') { hidden6 = hidden6 ? hidden6.split(',') : []; }
            PRIVACY_TRAY_HIDDEN.forEach(function (id) { if (hidden6.indexOf(id) < 0) { hidden6.push(id); } });
            box6.writeConfig('hiddenItems', hidden6);
        });
    }
    desk6.currentConfigGroup = ['General'];
    desk6.writeConfig('nizhoBarV6', 'done');
}
for (var n6 = 0; n6 < screenCount; n6++) {
    var madeDesk6 = desktopOnScreen(n6);
    if (madeDesk6) {
        madeDesk6.currentConfigGroup = ['General'];
        madeDesk6.writeConfig('nizhoBarV6', 'done');
    }
}

// --- One of each --------------------------------------------------------------------
// Whatever ran before, a bar never keeps two wordmarks, search buttons or status pills: the first of
// each stays. This heals bars that an earlier version of this script added them to twice.
var onceOnly = ['org.nizho.brand', 'org.nizho.search', 'org.nizho.statuspill', 'org.nizho.quicksettings'];
for (var dq = 0; keepPanels && dq < all.length; dq++) {
    if (all[dq].location != 'top') { continue; }
    for (var oi = 0; oi < onceOnly.length; oi++) {
        var seenOnce = false;
        var ws = all[dq].widgets();
        for (var wi = 0; wi < ws.length; wi++) {
            if (ws[wi].type != onceOnly[oi]) { continue; }
            if (seenOnce) { ws[wi].remove(); } else { seenOnce = true; }
        }
    }
}

// --- Going back from the top bar menu ---------------------------------------
// A newer image puts one menu in the top bar and takes the tray entries it replaces out of the saved panel.
// This image has no such menu (and no battery in its quick settings), so what was taken out and switched
// off comes back. The newer image's mark is cleared, so an update to it takes them out again.
for (var b = 0; keepPanels && b < all.length; b++) {
    var deskB = desktopOnScreen(all[b].screen);
    all[b].widgets().filter(function (w) { return w.type == 'org.kde.plasma.systemtray'; }).forEach(function (w) {
        var box = trayItems(w);
        if (!box) { return; }
        box.currentConfigGroup = ['General'];
        var list = function (k) { var v = box.readConfig(k, []); return typeof v == 'string' ? (v ? v.split(',') : []) : v; };
        var took = list('nizhoMenuTook'), hid = list('nizhoMenuHid');
        if (!took.length && !hid.length) { return; }
        var extra = list('extraItems'), hidden = list('hiddenItems');
        box.writeConfig('extraItems', extra.concat(took.filter(function (i) { return extra.indexOf(i) < 0; })));
        box.writeConfig('hiddenItems', hidden.concat(QS_COVERS.filter(function (i) { return took.indexOf(i) >= 0 && hidden.indexOf(i) < 0; })));
        box.writeConfig('disabledStatusNotifiers', list('disabledStatusNotifiers').filter(function (i) { return hid.indexOf(i) < 0; }));
        box.writeConfig('nizhoMenuTook', []);
        box.writeConfig('nizhoMenuHid', []);
        if (deskB) { deskB.currentConfigGroup = ['General']; deskB.writeConfig('nizhoBarV7', ''); }
    });
}

// --- Dock ---------------------------------------------------------------------
// The dock is Crystal Dock, its own window started at login (see desktop/crystal-dock/),
// not a Plasma panel: a panel can't grow icons above itself the way the macOS
// Dock does.

// --- Remove the original default panel(s) -----------------------------------
// Only on first login; later runs never remove a panel.
for (var j = 0; !keepPanels && j < all.length; j++) {
    if (made.indexOf(all[j].id) < 0) {
        all[j].remove();
    }
}
