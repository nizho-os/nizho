// Nizho desktop layout for KDE Plasma — evokes the Nizho design:
//   • a slim top bar (launcher + clock + spaces + system tray) on every screen
//   • the dock at the bottom is started separately (nizho-dock-switch)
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

// A widget of ours that did not fit this version of Plasma: a stand-in has its place (docs/LEFT-OUT-PARTS.md).
function leftOut(widget) {
    return fileExists('/usr/share/plasma/plasmoids/' + widget + '/contents/left-out');
}

// A new account's desktop starts on its look's wallpaper: the Ribbon that changes through the day in Light,
// Emerald Waves in Dark. Set later, by the first-login
// script, the global theme's plain picture showed first and changed about six seconds after sign-in
// (Nokia, 23 December). nizho-wallpaper prepare wrote the place and the picture just before Plasma started. Only a desktop
// still on the theme's picture (no picture of its own saved) is changed.
var RIBBON = '/usr/share/wallpapers/Nizho-Ribbon/contents/images/dynamic.avif';
var EMERALD = 'file://' + RIBBON + '#emerald';
var RIBBON_PLUGIN = 'com.github.zzag.dynamic';
function startOnNizho(desk) {
    if (desk.wallpaperPlugin != 'org.kde.image' || !fileExists(RIBBON)
        || !fileExists('/usr/share/plasma/wallpapers/' + RIBBON_PLUGIN + '/metadata.json')) {
        return;
    }
    desk.currentConfigGroup = ['Wallpaper', 'org.kde.image', 'General'];
    if (String(desk.readConfig('Image', '')) != '') {
        return;
    }
    var image = String(ConfigFile('nizhowallpaperrc', 'Default').readEntry('Image'));
    if (image != EMERALD) {
        image = 'file://' + RIBBON;
    }
    var place = ConfigFile('nizhowallpaperrc', 'Location');
    var lat = String(place.readEntry('Latitude')), lon = String(place.readEntry('Longitude'));
    var number = /^-?[0-9]{1,3}\.[0-9]{2}$/;
    desk.wallpaperPlugin = RIBBON_PLUGIN;
    desk.currentConfigGroup = ['Wallpaper', RIBBON_PLUGIN, 'General'];
    desk.writeConfig('Image', image);
    desk.writeConfig('NizhoDefault', image);   // ours, so it changes with the look (nizho-wallpaper)
    desk.writeConfig('FillMode', 2);
    desk.writeConfig('AutoDetectLocation', false);
    if (number.test(lat) && number.test(lon)) {
        desk.writeConfig('ManualLatitude', Number(lat));
        desk.writeConfig('ManualLongitude', Number(lon));
    }
}

// A new account's desktop has one widget, the Ribbon clock, at the top left: the first cell of the grid of "Edit
// widgets". Files on the desktop line up from the right, or the first ones would lie under it. Plasma's setting for
// that is mirrored in a language written from the right: there they start at the right without it. Only for an account
// that gets its first desktop: firstrun, which reshapes one that is already there, sets nizhoReshape.
var CLOCK = 'org.nizho.widget.clock';
function addDesktopClock(desk) {
    if (!fileExists('/usr/share/plasma/plasmoids/' + CLOCK + '/metadata.json') || leftOut(CLOCK) || desk.widgets(CLOCK).length > 0) {
        return;
    }
    desk.currentConfigGroup = ['General'];
    // The language as a code ("ar"); Plasma's own `language` is its English name.
    var words = typeof languageId === 'undefined' ? '' : String(languageId);
    desk.writeConfig('alignment', /^(ar|arc|ckb|dv|fa|he|iw|ks|ps|sd|ug|ur|yi)$/.test(words) ? 0 : 1);
    desk.writeConfig('arrangement', 1);
    // Unsorted, as after the first drag of a file: a new file then takes a free cell, and "Edit widgets" can keep it from
    // under a widget (DesktopFiles.qml). Sorted by name, Plasma's default, it moves the others along.
    desk.writeConfig('sortMode', -1);
    desk.addWidget(CLOCK, 16, 16, 160, 160);
}

// A screen seen for the first time gets Plasma's plain picture: org.kde.image with no picture saved. A picture anyone
// chose is saved, so such a desktop was never touched.
function neverChosen(desk) {
    if (desk.wallpaperPlugin != 'org.kde.image') {
        return false;
    }
    desk.currentConfigGroup = ['Wallpaper', 'org.kde.image', 'General'];
    return String(desk.readConfig('Image', '')) == '';
}

// Such a screen takes the wallpaper of the main one (screen 0; if that is itself the new one, of the next).
function takeTheMainWallpaper() {
    var from = null, blank = [];
    for (var s = 0; s < screenCount; s++) {
        var desk = desktopOnScreen(s);
        if (!desk) {
            continue;
        }
        if (neverChosen(desk)) {
            blank.push(desk);
        } else if (!from) {
            from = desk;
        }
    }
    if (!from || !blank.length) {
        return;
    }
    var plugin = from.wallpaperPlugin, group = ['Wallpaper', plugin, 'General'];
    from.currentConfigGroup = group;
    var settings = from.configKeys.map(function (key) { return [key, from.readConfig(key)]; });
    blank.forEach(function (desk) {
        desk.wallpaperPlugin = plugin;
        desk.currentConfigGroup = group;
        settings.forEach(function (one) { desk.writeConfig(one[0], one[1]); });
        desk.reloadConfig();
    });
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
// Plasma will not make a panel lower than the top and bottom corners of the Plasma style's frame
// (desktop/plasma-style/, 2 x 16 px). With 24 px corners this bar was 48 px high.
// Tray entries that quick settings (org.nizho.quicksettings) also offers.
var QS_COVERS = ['org.kde.plasma.volume', 'org.kde.plasma.networkmanagement',
    'org.kde.plasma.brightness', 'org.kde.plasma.bluetooth'];
// The capture dots show who is using the camera or microphone, so the microphone's own tray icon (plasma-pa's
// status notifier, whose Id is plasmashell_microphone) waits under the arrow.
var PRIVACY_TRAY_HIDDEN = ['plasmashell_microphone'];
// Tray entries the top bar menu takes the place of: they leave the tray. Two are not taken out, only
// their icons switched off, so they stay loaded: notifications, because the pop-ups live inside it, and
// the clipboard, so that its history is still kept after going back to an older image (both seen in a
// hidden session, 23 December).
var MENU_REPLACES = ['org.kde.kscreen', 'org.kde.plasma.battery', 'org.kde.plasma.bluetooth', 'org.kde.plasma.brightness',
    'org.kde.plasma.devicenotifier', 'org.kde.plasma.keyboardindicator',
    'org.kde.plasma.keyboardlayout', 'org.kde.plasma.manage-inputmethod', 'org.kde.plasma.mediacontroller',
    'org.kde.plasma.networkmanagement', 'org.kde.plasma.printmanager', 'org.kde.plasma.volume'];
var SWITCHED_OFF = ['org.kde.plasma.notifications', 'org.kde.plasma.clipboard'];

var BAR_HEIGHT = 36;   // room for the round search button and the status pill
var OLD_BAR_HEIGHT = 34;

// A list setting of a tray. Plasma hands one back as text on some versions.
function listOf(box, key) {
    box.currentConfigGroup = ['General'];
    var value = box.readConfig(key, []);
    if (typeof value == 'string') { value = value ? value.split(',') : []; }
    return value;
}

function without(list, ids) { return list.filter(function (id) { return ids.indexOf(id) < 0; }); }

function withAll(list, ids) { return list.concat(without(ids, list)); }

// The spaces switcher: the virtual desktops as a hairline ridge, one peak per desktop with the
// current one marked, a click switches. It hides itself while there is only one desktop.
// The Ribbon Dock shows the desktops itself. While it is the dock this mark is there (nizho-dock-spaces), from the start in
// a new account, and no bar gets a switcher; the change to Classic adds it to every bar.
var RIBBON_HAS_THE_SPACES = fileExists('~/.config/nizho/dock-spaces-done');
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
    if (!RIBBON_HAS_THE_SPACES) { addSpaces(bar); }
    var tray = bar.addWidget('org.kde.plasma.systemtray');
    // The tray is for other apps' icons: what the menu button beside the clock covers is not in it, and
    // neither are KDE Connect (off by default, see Containerfile), Weather (offers to set up a weather
    // service), Vaults and KDE's camera icon (the capture dots say the same). All can be switched back on
    // in the tray's settings. knownItems lists them as already seen, so Plasma doesn't add them back.
    var trayBox = trayItems(tray);
    if (trayBox) {
        var shown = SWITCHED_OFF.slice();
        trayBox.currentConfigGroup = ['General'];
        trayBox.writeConfig('extraItems', shown);
        trayBox.writeConfig('hiddenItems', PRIVACY_TRAY_HIDDEN);
        // Loaded but without an icon. nizhoMenuHid says which we switched off.
        trayBox.writeConfig('disabledStatusNotifiers', SWITCHED_OFF);
        trayBox.writeConfig('nizhoMenuHid', SWITCHED_OFF);
        trayBox.writeConfig('nizhoMenuTook', MENU_REPLACES);
        trayBox.writeConfig('knownItems',
            shown.concat(MENU_REPLACES, ['org.kde.kdeconnect', 'org.kde.plasma.vault', 'org.kde.plasma.weather',
                'org.kde.plasma.cameraindicator']));
    }
    bar.addWidget('org.nizho.quicksettings');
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

if (keepPanels) {
    takeTheMainWallpaper();
}

// Each screen gets a bar once. The screen's desktop remembers it, so a bar
// someone removes from a screen is not added back, until they ask for it in
// Settings (nizho-panels --back, which sets nizhoBringBack).
var bringBack = typeof nizhoBringBack !== 'undefined';
var made = [];
for (var s = 0; s < screenCount; s++) {
    var desk = desktopOnScreen(s);
    if (!desk) {
        continue;
    }
    desk.currentConfigGroup = ['General'];
    if (keepPanels && !bringBack && desk.readConfig('nizhoTopBar', '') == 'added') {
        continue;
    }
    if (!keepPanels) {
        startOnNizho(desk);
        if (s == 0 && typeof nizhoReshape === 'undefined') {
            addDesktopClock(desk);
        }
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
    if (!hasSpaces && !RIBBON_HAS_THE_SPACES) {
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

// --- Bars made before the top bar menu --------------------------------------------
// Once per screen, and only where the menu button is: the tray entries it replaces leave the tray, and the
// icons of notifications and clipboard are switched off (the entries stay). An entry the user set to
// always show stays. One added back afterwards stays too, as the screen's desktop remembers this was done.
// The button moves beside the clock only if it is still where it was put, right after the status pill.
// A version of Nizho without the menu has only an empty stand-in for the button: that counts as no button.
var noMenu = leftOut('org.nizho.quicksettings');
function useMenu(box) {
    var keep = listOf(box, 'shownItems');
    var gone = without(MENU_REPLACES, keep);
    var extra = listOf(box, 'extraItems');
    if (extra.length > 0) {
        // What this took out, so it can be given back if the button is ever removed.
        box.writeConfig('nizhoMenuTook', extra.filter(function (id) { return gone.indexOf(id) >= 0; }));
        box.writeConfig('extraItems', without(extra, gone));
    }
    box.writeConfig('knownItems', withAll(listOf(box, 'knownItems'), MENU_REPLACES));
    box.writeConfig('hiddenItems', without(listOf(box, 'hiddenItems'), gone));
    var off = listOf(box, 'disabledStatusNotifiers');
    var ours = SWITCHED_OFF.filter(function (id) {
        return extra.indexOf(id) >= 0 && keep.indexOf(id) < 0 && off.indexOf(id) < 0;
    });
    if (ours.length > 0) {
        box.writeConfig('disabledStatusNotifiers', off.concat(ours));
        box.writeConfig('nizhoMenuHid', ours);
    }
}

// What is on a bar, left to right. Plasma 6.7 keeps that order in AppletOrder: widgets() lists them as
// they were made, and writing a widget's index does nothing (seen in a hidden session, 23 December).
function shownOrder(bar) {
    bar.currentConfigGroup = ['General'];
    var saved = String(bar.readConfig('AppletOrder', '')).split(';');
    function place(w) { var at = saved.indexOf(String(w.id)); return at < 0 ? saved.length : at; }
    return bar.widgets().slice().sort(function (a, b) { return place(a) - place(b); });
}

// Plasma reads the new order when it next starts, so the button moves at the next sign-in.
function moveBesideClock(bar) {
    var row = shownOrder(bar);
    var types = row.map(function (w) { return w.type; });
    var pill = types.indexOf('org.nizho.statuspill');
    var menu = types.indexOf('org.nizho.quicksettings');
    var clock = types.indexOf('org.kde.plasma.digitalclock');
    if (pill >= 0 && menu == pill + 1 && clock > menu + 1) {
        var moved = row.splice(menu, 1)[0];
        row.splice(clock - 1, 0, moved);
        bar.currentConfigGroup = ['General'];
        bar.writeConfig('AppletOrder', row.map(function (w) { return w.id; }).join(';'));
    }
}

function trays(panel) {
    return panel.widgets().filter(function (w) { return w.type == 'org.kde.plasma.systemtray'; })
        .map(trayItems).filter(function (box) { return !!box; });
}

for (var q7 = 0; keepPanels && !noMenu && q7 < all.length; q7++) {
    var bar7 = all[q7];
    var desk7 = desktopOnScreen(bar7.screen);
    if (bar7.location != 'top' || !desk7 || indexOfType(bar7, 'org.nizho.quicksettings') < 0) {
        continue;
    }
    desk7.currentConfigGroup = ['General'];
    if (desk7.readConfig('nizhoBarV7', '') == 'done') {
        continue;
    }
    trays(bar7).forEach(useMenu);
    moveBesideClock(bar7);
    desk7.currentConfigGroup = ['General'];
    desk7.writeConfig('nizhoBarV7', 'done');
}
// A screen is marked only once it has the button: a bar that gets it back later still loses the duplicates.
var menuScreens = panels().filter(function (p) { return indexOfType(p, 'org.nizho.quicksettings') >= 0; })
    .map(function (p) { return p.screen; });
for (var n7 = 0; !noMenu && n7 < screenCount; n7++) {
    var madeDesk7 = desktopOnScreen(n7);
    if (madeDesk7 && menuScreens.indexOf(n7) >= 0) {
        madeDesk7.currentConfigGroup = ['General'];
        madeDesk7.writeConfig('nizhoBarV7', 'done');
    }
}

// --- No menu button anywhere ----------------------------------------------------
// Someone removed it, or this version comes without it: the tray gets back what this script took out of it, and the icons it switched off,
// or the bar would have no network, sound, battery or clipboard history. Only what this script did. The
// screens are no longer marked done, so adding the button back takes the duplicates out again.
var panelsNow = panels();
var hasMenu = !noMenu && panelsNow.some(function (p) {
    return p.widgets().some(function (w) { return w.type == 'org.nizho.quicksettings'; });
});
for (var g = 0; (keepPanels || noMenu) && !hasMenu && g < panelsNow.length; g++) {
    trays(panelsNow[g]).forEach(function (box) {
        var took = listOf(box, 'nizhoMenuTook');
        if (took.length > 0) {
            box.writeConfig('extraItems', withAll(listOf(box, 'extraItems'), took));
            box.writeConfig('nizhoMenuTook', []);
        }
        var ours = listOf(box, 'nizhoMenuHid');
        if (ours.length > 0) {
            box.writeConfig('disabledStatusNotifiers', without(listOf(box, 'disabledStatusNotifiers'), ours));
            box.writeConfig('nizhoMenuHid', []);
        }
    });
}
for (var u = 0; (keepPanels || noMenu) && !hasMenu && u < screenCount; u++) {
    var bare = desktopOnScreen(u);
    if (bare) {
        bare.currentConfigGroup = ['General'];
        bare.writeConfig('nizhoBarV7', '');
    }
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
