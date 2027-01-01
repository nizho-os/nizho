// Programs the launcher keeps out of its list of all apps. Each one starts as before, from a terminal or by the program
// that needs it; nothing is removed or changed on the computer. scripts/test-launcher-lists.py checks this file.
//
// SPDX-License-Identifier: GPL-3.0-or-later
.pragma library

// Technical programs: nobody looks for them in a list, and who needs one knows its name. The search finds them.
const TECHNICAL = {
    "firewall-config": "Firewall: firewalld's own editor; the firewall is in Settings",
    "fcitx5-configtool": "Fcitx 5 Configuration: the typing program's own settings; languages are in Settings",
    "org.kde.akonadiimportwizard": "KMail Import Wizard: takes mail over from another mail program",
    "org.kde.kaccounts-fedora-settings": "Fedora Account Settings: for people who work on Fedora",
    "org.kde.kdeconnect.nonplasma": "KDE Connect Indicator: for desktops other than Plasma",
    "org.kde.kjournaldbrowser": "Journald Browser: the system's log",
    "org.kde.ktnef": "KTnef: opens winmail.dat attachments",
    "org.kde.kwatchgnupg": "GnuPG Log Viewer: the log of the encryption program",
    "org.kde.partitionmanager": "KDE Partition Manager: Disks does the everyday part",
    "org.kde.pimdataexporter": "PIM Data Exporter: moves the data of Mail and Calendar to another computer",
    "org.kde.sieveeditor": "Sieve Editor: mail filters on a server",
    "setroubleshoot": "SELinux Troubleshooter: messages of the system's access rules",
    "system-config-language": "Language: Fedora's own tool; languages are in Settings"
}

// A second "Settings" beside Nizho's: not in the list and not in the search. Nizho's own buttons still open its pages.
const NOWHERE = {
    "kdesystemsettings": "KDE System Settings",
    "systemsettings": "System Settings"
}

// "applications:org.kde.ktnef.desktop", "org.kde.ktnef.desktop" and "file:///usr/share/applications/org.kde.ktnef.desktop"
// all name the same program.
function plainId(id) {
    return String(id || "").replace(/^applications:/, "").replace(/^.*\//, "").replace(/\.desktop(\?.*)?$/, "")
}

function has(names, app) {
    return Object.prototype.hasOwnProperty.call(names, app)
}

function inList(id) {
    const app = plainId(id)
    return !has(TECHNICAL, app) && !has(NOWHERE, app)
}

function inSearch(id) {
    return !has(NOWHERE, plainId(id))
}
