import QtQuick
import QtTest
import "../../desktop/plasma-launcher/contents/ui/Match.js" as Match
import "../../desktop/plasma-launcher/contents/ui/SettingsPages.js" as SettingsPages
import "../../desktop/plasma-launcher/contents/ui/HiddenApps.js" as HiddenApps

// The launcher's search results: a typed word must start a word of the name or the line under it.
TestCase {
    name: "LauncherMatch"

    function test_shown_data() {
        return [
            { tag: "name", typed: "konsole", name: "Konsole", desc: "Terminal", want: true },
            { tag: "name start", typed: "kon", name: "Konsole", desc: "Terminal", want: true },
            { tag: "plain name, own name typed", typed: "dolphin", name: "Files", desc: "Dolphin", want: true },
            { tag: "line under the name", typed: "term", name: "Konsole", desc: "Terminal", want: true },
            { tag: "later word", typed: "browser", name: "Firefox", desc: "Web Browser", want: true },
            { tag: "two words", typed: "web brow", name: "Firefox", desc: "Web Browser", want: true },
            { tag: "case and spaces", typed: "  FIRE ", name: "Firefox", desc: "Web Browser", want: true },
            { tag: "accents", typed: "cafe", name: "Café Menu", desc: "", want: true },
            { tag: "word after a dash", typed: "monitor", name: "btop++", desc: "System-Monitor", want: true },
            { tag: "curly apostrophe", typed: "behav", name: "System Settings", desc: "Configure the system’s behavior", want: true },
            { tag: "tamil name", typed: "தமி", name: "தமிழ் அகராதி", desc: "", want: true },
            { tag: "one letter starts the name", typed: "y", name: "Yakuake", desc: "Drop-down Terminal", want: true },
            { tag: "one letter only in the line under", typed: "y", name: "Keysmith", desc: "Manage your OTP tokens", want: false },
            { tag: "three letters in the line under", typed: "dro", name: "Yakuake", desc: "Drop-down Terminal", want: true },
            { tag: "nothing typed", typed: "", name: "Anything", desc: "", want: true },
            { tag: "name with a dash", typed: "wifi", name: "Wi-Fi & Networking", desc: "", want: true },
            { tag: "wifi does not list others", typed: "wifi", name: "KCalc", desc: "Scientific Calculator", want: false },
            { tag: "dark mode is not Night Light", typed: "dark mode", name: "Night Light", desc: "Adjust screen color temperature based on time", want: false },
            { tag: "vpn does not list others", typed: "vpn", name: "Kate", desc: "Advanced Text Editor", want: false },
            { tag: "night light does not list a game", typed: "night light", name: "Knights", desc: "Chess game", want: false },
            { tag: "four letters of an everyday word", typed: "pass", name: "KRuler", desc: "Screen Ruler", want: false },
            { tag: "password", typed: "password", name: "KWalletManager", desc: "Wallet Management Tool", want: true },
            { tag: "password does not list other accounts", typed: "password", name: "Online Accounts", desc: "Configure your internet accounts", want: false },
            { tag: "name in two words", typed: "libreoffice", name: "Libre Office", desc: "", want: true },
            { tag: "everyday word, uninstall", typed: "uninstall", name: "App Library", desc: "Find and install apps", want: true },
            { tag: "everyday word, remove", typed: "remove", name: "App Library", desc: "Find and install apps", want: true },
            { tag: "a word of the longer line that is gone, flathub", typed: "flathub", name: "App Library", desc: "Find and install apps", want: true },
            { tag: "pair does not list others", typed: "pair", name: "KPatience", desc: "Solitaire card game", want: false },
            { tag: "everyday word, uninstall in Discover", typed: "uninstall", name: "Discover", desc: "Software Center", want: true },
            { tag: "kind of app, file manager", typed: "file manager", name: "Files", desc: "Dolphin", want: true },
            { tag: "kind of app, image", typed: "image", name: "Gallery", desc: "Gwenview", want: true },
            { tag: "kind of app, image viewer", typed: "image viewer", name: "Gallery", desc: "Gwenview", want: true },
            { tag: "kind of app, document viewer", typed: "document viewer", name: "Documents", desc: "Okular", want: true },
            { tag: "kind of app, mail client", typed: "mail client", name: "Mail", desc: "KMail", want: true },
            { tag: "kind of app, music player", typed: "music player", name: "Music", desc: "Elisa", want: true },
            { tag: "kind of app, archiving", typed: "archiving", name: "Archives", desc: "Ark", want: true },
            { tag: "kind of app, capture", typed: "capture", name: "Screenshot", desc: "Spectacle", want: true },
            { tag: "kind of app, file manager is not Ark", typed: "file manager", name: "Archives", desc: "Ark", want: false },
            { tag: "everyday word being typed", typed: "unins", name: "App Library", desc: "Find and install apps", want: true },
            { tag: "everyday word, vscode", typed: "vscode", name: "Visual Studio Code", desc: "Text Editor", want: true },
            { tag: "everyday word, email", typed: "email", name: "KMail", desc: "Mail Client", want: true },
            { tag: "dark mode is not KDE's colours", typed: "dark mode", name: "Colors", desc: "Choose color scheme", want: false },
            { tag: "other console", typed: "konsole", name: "Akonadi Console", desc: "Akonadi Management and Debugging Console", want: false },
            { tag: "hidden keyword", typed: "youtube", name: "Online Accounts", desc: "Configure your internet accounts such as Google, Live, Owncloud", want: false },
            { tag: "letter inside a word", typed: "y", name: "Kitty", desc: "Terminal emulator", want: false },
            { tag: "letters out of order", typed: "fire", name: "KDiskFree", desc: "View Disk Usage", want: false },
            { tag: "one of two words missing", typed: "web mail", name: "Firefox", desc: "Web Browser", want: false },
        ]
    }
    function test_shown(d) {
        compare(Match.shown(d.typed, d.name, d.desc), d.want)
    }

    // The first own page for what is typed: [name, 2 for a word typed in full, 1 for the beginning of one].
    function first(typed) {
        const fit = SettingsPages.PAGES.map(p => [p.name, SettingsPages.fits(typed, p)]).filter(p => p[1] > 0)
        return (fit.filter(p => p[1] === 2)[0] || fit[0] || ["", 0]).join()
    }
    function test_pages_data() {
        const full = {
            "battery": "Battery", "dock": "Dock", "wallpaper": "Wallpaper", "display": "Display", "top bar": "Top bar", "widgets": "Widgets",
            "backup": "Backup", "text size": "Fonts and text size", "touchpad": "Touchpad", "bluetooth": "Bluetooth", "update": "Updates",
            "firewall": "Firewall", "vpn": "VPN", "wifi": "Wi-Fi", "Wi-Fi": "Wi-Fi", "sound": "Sound", "volume": "Sound", "brightness": "Display",
            "resolution": "Display", "dark mode": "Light or dark", "night light": "Night light", "pair": "Bluetooth", "password": "Users and password",
            "keyboard layout": "Keyboard", "printer": "Printers", "lock screen": "Screen locking", "time zone": "Date and time zone",
            "language": "Language and region", "notifications": "Notifications", "dns": "Encrypted DNS", "storage": "Free space",
            "ssh": "Remote login", "shortcuts": "Shortcuts", "change wallpaper": "Wallpaper", "battery settings": "Battery", "  DOCK ": "Dock",
            "tap to click": "Touchpad", "about": "This computer", "sleep": "Sleep and lid", "screen saver": "Screen saver" }
        const rows = Object.keys(full).map(typed => ({ tag: typed, typed, want: full[typed] + ",2" }))
        // The names KDE gives these pages, which the search leaves out, still lead to ours.
        for (const typed of ["Wi-Fi & Networking", "Display Configuration", "Global Theme", "Colors", "Day-Night Cycle", "Animations", "Application Permissions",
            "Software Update", "Power Management", "Region & Language", "Date & Time", "Default Applications", "Autostart", "Screen Locking", "About this System"])
            rows.push({ tag: "KDE's name, " + typed, typed, some: true })
        // KDE's page for the sign-in screen can take Nizho's away, and we have none.
        rows.push({ tag: "none, the sign-in screen", typed: "Login Screen", want: ",0" })
        const started = { "batt": "Battery", "wallp": "Wallpaper", "blueto": "Bluetooth", "firew": "Firewall", "touch": "Touchpad", "text si": "Fonts and text size" }
        for (const typed of Object.keys(started)) rows.push({ tag: "beginning, " + typed, typed, want: started[typed] + ",1" })
        for (const typed of ["", " ", "settings", "the", "konsole", "xyz", "firefox", "calculator", "=12*8", "battery konsole", "தமிழ்"])
            rows.push({ tag: "none, " + typed, typed, want: ",0" })
        return rows
    }
    function test_pages(d) {
        if (d.some) verify(first(d.typed) !== ",0")
        else compare(first(d.typed), d.want)
    }

    // Which programs the launcher keeps out, whatever way their name is written.
    function test_hidden() {
        for (const id of ["org.kde.ktnef.desktop", "applications:org.kde.ktnef.desktop", "file:///usr/share/applications/org.kde.ktnef.desktop"]) {
            verify(!HiddenApps.inList(id) && HiddenApps.inSearch(id), id)
        }
        verify(!HiddenApps.inList("applications:systemsettings.desktop") && !HiddenApps.inSearch("applications:systemsettings.desktop"))
        for (const id of ["org.kde.kmouth.desktop", "org.kde.discover.desktop", "org.nizho.settings.desktop", "", "applications:toString.desktop"]) {
            verify(HiddenApps.inList(id) && HiddenApps.inSearch(id), id)
        }
    }

    // The letter each app is listed under in the A to Z list.
    function test_letter() {
        compare(Match.letter("Files"), "F");
        compare(Match.letter("élan"), "E");
        compare(Match.letter("  \"Quoted\""), "Q");
        compare(Match.letter("7-Zip"), "#");
        compare(Match.letter("தமிழ் அகராதி"), "த");
        compare(Match.letter(""), "#");
        compare(Match.letter("😀 Faces"), "#", "a sign of two units is not cut in half");
        compare(Match.letter("★ Stars"), "#");
        compare(Match.letter("한국어"), "한");
    }
}
