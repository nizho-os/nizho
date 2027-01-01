// What people type for a setting, and the place in Settings where it is. The launcher shows these before anything
// KDE has (SearchList.qml). One line for each: the name on the screen, the page, and the words, separated by commas.
// A word typed in full puts its line first in the list; the beginning of one finds it too.
//
//   page    an address of Settings (nizho-shell/nizho-settings/src/address.rs)
//   icon    only where the page has an icon of its own; the others have the icon of Settings
//   opens   something else than Settings; see open() in FullRepresentation.qml
//
// scripts/test-launcher-lists.py checks that each page is there and that no word stands on two lines.
//
// SPDX-License-Identifier: GPL-3.0-or-later
.pragma library
.import "Match.js" as Match

const PAGES = [
    { name: "Wi-Fi", page: "Wi-Fi", icon: "nizho-wifi", words: "wifi, wireless, internet, network, networks, networking, ethernet, connection, hidden network, wifi password" },
    { name: "Bluetooth", page: "Bluetooth", icon: "nizho-bluetooth", words: "bluetooth, pair, pairing, headphones, headset, earphones, earbuds" },
    { name: "Sound", page: "Sound", icon: "nizho-sound", words: "sound, audio, volume, speaker, speakers, microphone, mic, mute" },
    { name: "Display", page: "Devices", words: "display, displays, screen, monitor, monitors, resolution, brightness, scale, scaling, refresh rate, rotate screen, second screen, multiple monitors, projector, hdmi" },
    { name: "Keyboard", page: "Devices", words: "keyboard, keyboard layout, layout, typing, input language" },
    { name: "Touchpad", page: "Devices/touchpad", words: "touchpad, trackpad, gestures, gesture, swipe, scrolling, natural scrolling, tap to click" },
    { name: "Mouse", page: "Devices", words: "mouse, pointer, pointer speed, mouse speed, cursor speed" },
    { name: "Printers", page: "Devices", words: "printer, printers, print queue" },
    { name: "Accessibility", page: "Devices", words: "accessibility, screen reader, magnifier, zoom, sticky keys" },
    { name: "Phone linking", page: "Devices/phone", words: "phone, link phone, phone link" },
    { name: "Wallpaper", page: "Appearance", words: "wallpaper, wallpapers, background, desktop background, desktop picture" },
    { name: "Light or dark", page: "Appearance", words: "dark mode, dark theme, dark, light mode, light theme, theme, themes, global theme, appearance" },
    { name: "Accent colour", page: "Appearance", words: "accent, accent color, colour, colours, color, colors" },
    { name: "Night light", page: "Appearance", words: "night light, nightlight, blue light, warm colours, warm colors, day-night cycle" },
    { name: "Fonts and text size", page: "Appearance", words: "text size, bigger text, larger text, font, fonts, font size" },
    { name: "Dock", page: "Appearance", words: "dock, taskbar, dock position" },
    { name: "Screen saver", page: "Appearance", words: "screen saver, screensaver" },
    { name: "Reduce motion", page: "Appearance", words: "animation, animations, motion" },
    { name: "Top bar", page: "Desktop", words: "top bar, topbar, bar, panel, menu bar" },
    { name: "Crest", page: "Desktop", words: "crest" },
    { name: "Shortcuts", page: "Desktop", words: "shortcut, shortcuts, hotkey, hotkeys" },
    { name: "Widgets", opens: "desktop", says: "Right-click the desktop to add or change them", words: "widget, widgets, desktop widgets" },
    { name: "Firewall", page: "Privacy/firewall", words: "firewall, ports, open ports" },
    { name: "App permissions", page: "Privacy/permissions", words: "permissions, permission, app permissions, application permissions, camera, webcam" },
    { name: "Encrypted DNS", page: "Privacy/dns", words: "dns, encrypted dns, dns server" },
    { name: "VPN", opens: "kcm_networkmanagement", says: "Add or change a VPN", words: "vpn, wireguard, openvpn" },
    { name: "Free space", page: "Overview", words: "free space, disk space, storage" },
    { name: "Backup", page: "Backup", words: "backup, back up, backups, restore files" },
    { name: "Meeting mode", page: "Meeting mode", words: "meeting, meeting mode, do not disturb, dnd" },
    { name: "Updates", page: "Updates", icon: "nizho-update", words: "update, updates, upgrade, software update, system update, nizho version" },
    { name: "Battery", page: "Battery", words: "battery, charging, charge limit, battery saver, power saver, battery health" },
    { name: "Language and region", page: "General", words: "language, languages, region, formats, region language" },
    { name: "Date and time zone", page: "General", words: "date, time, clock, time zone, timezone, date and time" },
    { name: "Users and password", page: "General", words: "user, users, account, accounts, password, change password, profile picture" },
    { name: "Default apps", page: "General", words: "default apps, default app, default applications, default browser" },
    { name: "Notifications", page: "General", words: "notification, notifications, alerts" },
    { name: "Startup apps", page: "General", words: "startup, startup apps, autostart" },
    { name: "Sleep and lid", page: "General", words: "sleep, lid, suspend, power, power button, power management, screen timeout" },
    { name: "Screen locking", page: "General", words: "lock screen, screen lock, screen locking" },
    { name: "Sign-in screen", page: "General", words: "sign in, sign-in screen, login screen, login" },
    { name: "This computer", page: "General", words: "about, about this computer, this computer, computer name, about this system" },
    { name: "Developer tools", page: "Developer tools", words: "developer, developer tools" },
    { name: "Remote login", page: "Advanced", words: "remote login, ssh" }
]

// KDE's own pages for the same things, and Nizho's programs that only open one of the pages above. The search leaves
// them out, so that each setting is there once. They still start from a terminal, from Settings and from All apps.
const TWINS = [
    "kcm_networkmanagement", "kcm_mobile_wifi", "kcm_mobile_wired", "org.nizho.wifi",
    "kcm_bluetooth", "org.nizho.bluetooth",
    "kcm_pulseaudio", "org.nizho.sound",
    "kcm_kscreen", "kcm_keyboard", "kcm_touchpad", "kcm_mouse", "kcm_printer_manager", "kcm_access",
    "kcm_wallpaper", "kcm_lookandfeel", "kcm_colors", "kcm_nightlight", "kcm_nighttime", "kcm_fonts", "kcm_animations",
    "kcm_keys", "kcm_firewall", "kcm_app-permissions", "org.nizho.perms", "kcm_updates",
    "kcm_powerdevilprofilesconfig", "kcm_mobile_power", "kcm_regionandlang", "kcm_clock", "kcm_users", "kcm_componentchooser",
    "kcm_notifications", "kcm_autostart", "kcm_screenlocker", "kcm_plasmalogin", "kcm_sddm", "kcm_about-distro", "kcm_landingpage"
]

// Words around what is looked for: "change wallpaper", "battery settings".
const ASIDE = ["a", "the", "my", "change", "set", "open", "setting", "settings", "configuration", "options", "page"]

function plain(text) {
    return Match.words(text).join("")
}

// 2: a name or a word of the line, typed in full. 1: the beginning of one. 0: not this line.
function fits(typed, page) {
    const want = Match.words(typed).filter((w, i, all) => !(all.length > 1 && ASIDE.indexOf(w) >= 0))
    if (want.length === 0 || (want.length === 1 && ASIDE.indexOf(want[0]) >= 0)) {
        return 0
    }
    const asked = want.join("")
    const said = page.words.split(",").concat(page.name)
    if (asked.length > 1 && said.some(w => plain(w) === asked)) {
        return 2
    }
    // One or two letters start too many words: only the first word of the name.
    if (asked.length < 3) {
        return plain(page.name).startsWith(asked) ? 1 : 0
    }
    const have = Match.words(said.join(" "))
    return want.every(w => have.some(h => h.startsWith(w))) || said.some(w => plain(w).startsWith(asked)) ? 1 : 0
}

// The line under the name.
function says(page) {
    return page.says || (page.page === page.name ? "Settings" : "Settings › " + page.page.split("/")[0])
}
