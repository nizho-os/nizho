import QtQuick
import QtTest
import "../../desktop/plasma-launcher/contents/ui/Match.js" as Match

// The launcher's search results: a typed word must start a word of the name or the line under it.
TestCase {
    name: "LauncherMatch"

    function test_shown_data() {
        return [
            { tag: "name", typed: "konsole", name: "Konsole", desc: "Terminal", want: true },
            { tag: "name start", typed: "kon", name: "Konsole", desc: "Terminal", want: true },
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
            { tag: "password of an account", typed: "password", name: "Users", desc: "Manage user accounts", want: true },
            { tag: "password does not list other accounts", typed: "password", name: "Online Accounts", desc: "Configure your internet accounts", want: false },
            { tag: "name in two words", typed: "libreoffice", name: "Libre Office", desc: "", want: true },
            { tag: "everyday word, resolution", typed: "resolution", name: "Display Configuration", desc: "Manage and configure monitors and displays", want: true },
            { tag: "everyday word, uninstall", typed: "uninstall", name: "Discover", desc: "Software Center", want: true },
            { tag: "everyday word being typed", typed: "unins", name: "Discover", desc: "Software Center", want: true },
            { tag: "everyday word, vscode", typed: "vscode", name: "Visual Studio Code", desc: "Text Editor", want: true },
            { tag: "everyday word, vpn", typed: "vpn", name: "Wi-Fi & Networking", desc: "", want: true },
            { tag: "everyday word, email", typed: "email", name: "KMail", desc: "Mail Client", want: true },
            { tag: "two everyday words", typed: "dark mode", name: "Colors", desc: "Choose color scheme", want: true },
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
}
