import QtQuick
import QtTest
import org.nizho.widgets
import "titles-hidden-cases.js" as Hidden

// What the desktop widgets share: whether an app is in front, whether a widget can be seen, and whether a title
// may be named. Plasma's modules are stand-ins (scripts/qml/fakes).
TestCase {
    id: stage
    name: "WidgetState"

    Component { id: sourceC; CaptureSource {} }
    Component { id: mediaC; MediaData {} }
    Component { id: wifiC; WifiData {} }
    Component { id: privacyC; PrivacyData {} }
    Component { id: dndC; DndData { property real at: 1000000000000; clock: function () { return at } } }

    function win(x, active, maximized) {
        return { IsActive: !!active, IsMaximized: !!maximized, IsFullScreen: false, ScreenGeometry: Qt.rect(x, 0, 1920, 1080) }
    }
    function cleanup() {
        DesktopState.tasks.clear()
        DesktopState.locked = false
        DesktopState.desktopFocused = false
        wait(0)
    }

    function test_an_app_in_front() {
        verify(!DesktopState.appInFront)
        DesktopState.tasks.append(win(0, true))
        tryCompare(DesktopState, "appInFront", true)
        // A menu of the shell takes the focus: neither the app nor the desktop has it, so nothing changes.
        DesktopState.tasks.setProperty(0, "IsActive", false)
        wait(20)
        verify(DesktopState.appInFront)
        // A click on the desktop.
        DesktopState.desktopFocused = true
        verify(!DesktopState.appInFront)
        DesktopState.desktopFocused = false
        verify(!DesktopState.appInFront)
        DesktopState.tasks.setProperty(0, "IsActive", true)
        tryCompare(DesktopState, "appInFront", true)
        DesktopState.tasks.clear()
        tryCompare(DesktopState, "appInFront", false)
    }

    function test_only_the_screen_behind_a_maximised_window_is_covered() {
        DesktopState.tasks.append(win(0, true))
        wait(20)
        verify(DesktopState.showing(0, 0) && DesktopState.showing(1920, 0))
        DesktopState.tasks.setProperty(0, "IsMaximized", true)
        tryVerify(function () { return !DesktopState.showing(0, 0) })
        verify(DesktopState.showing(1920, 0))
        DesktopState.tasks.setProperty(0, "IsMaximized", false)
        DesktopState.tasks.setProperty(0, "IsFullScreen", true)
        wait(20)
        verify(!DesktopState.showing(0, 0))
        DesktopState.lock.dbusActiveChanged(true)
        verify(!DesktopState.showing(1920, 0))
        DesktopState.lock.dbusActiveChanged(false)
        verify(DesktopState.showing(1920, 0))
    }

    function dots(source, there, state, captures) {
        source.watcher.registered = there
        if (!there)
            return
        var p = {}
        if (state !== "") p.State = state
        if (captures !== "") p.Captures = captures
        source.state.properties = p
    }

    function test_titles_are_hidden_as_in_the_menu_and_in_crest() {
        verify(Hidden.CASES.length > 10)
        for (var i = 0; i < Hidden.CASES.length; i++) {
            var c = Hidden.CASES[i], s = createTemporaryObject(sourceC, this)
            compare(s.titlesHidden, "off")
            dots(s, c.there, c.state, c.captures)
            tryCompare(s, "titlesHidden", c.why, 1000, JSON.stringify(c))
        }
    }

    function test_titles_stay_hidden_between_the_question_and_the_share() {
        var s = createTemporaryObject(sourceC, this)
        s.calm.interval = 300
        dots(s, true, "ok", '[{"kind":"screen"}]')
        compare(s.titlesHidden, "unread")
        tryCompare(s, "titlesHidden", "shared")
        dots(s, true, "ok", "[]")
        compare(s.titlesHidden, "shared")
        tryCompare(s, "titlesHidden", "")
        s.watcher.registered = false
        compare(s.titlesHidden, "off")
        s.watcher.registered = true
        compare(s.titlesHidden, "unread")
    }

    function test_a_reading_that_failed_is_not_no_use() {
        var s = createTemporaryObject(sourceC, this)
        dots(s, true, "unknown", "[]")
        verify(!s.known)
        dots(s, true, "ok", "[]")
        verify(s.known)
        dots(s, false)
        verify(!s.known)
        var p = createTemporaryObject(privacyC, this)
        verify(!p.available && !p.running)
    }

    function test_a_hidden_title_leaves_no_name_behind() {
        var m = createTemporaryObject(mediaC, this)
        verify(m.present && !m.named)
        compare(m.title + m.artist + m.app + m.art, "")
        m.hiddenWhy = ""
        verify(m.title !== "")
    }

    function test_do_not_disturb_counts_what_an_app_asks_for() {
        var d = createTemporaryObject(dndC, this)
        verify(!d.state.on)
        d.settings.notificationsInhibitedByApplication = true
        verify(d.state.on)
        d.toggle()
        verify(!d.state.on && !d.settings.notificationsInhibitedByApplication)
        d.toggle()
        verify(d.state.on)
        d.toggle()
        verify(!d.state.on)
        compare(d.settings.saves, 3)
        d.settings.notificationsInhibitedUntil = new Date("nonsense")
        verify(!d.state.on)
    }
    function test_a_timed_do_not_disturb_ends_by_itself() {
        var d = createTemporaryObject(dndC, this)
        // The desktop has been up for a day when the person asks for an hour of quiet.
        d.at += 86400000
        d.settings.notificationsInhibitedUntil = new Date(d.at + 3600000)
        verify(d.state.on)
        // The wait stands still while the computer sleeps, so it looks at the clock at least once a minute.
        verify(d.expiry.running && d.expiry.interval <= 60000, d.expiry.interval)
        d.at += 3599950
        d.expiry.triggered()
        verify(d.state.on && d.expiry.running)
        d.at += 60
        tryVerify(function () { return !d.state.on }, 2000)
        verify(!d.expiry.running)
        // One without a real end: a look every 24 days, more than a timer can hold is never asked for.
        d.settings.notificationsInhibitedUntil = new Date(d.at + 3650 * 86400000)
        verify(d.state.on && d.expiry.running)
        verify(d.expiry.interval > 86400000 && d.expiry.interval <= 2147483647, d.expiry.interval)
        d.expiry.triggered()
        verify(d.state.on && d.expiry.running)
        d.settings.notificationsInhibitedUntil = undefined
        verify(!d.state.on && !d.expiry.running)
    }

    // One look for all widgets of a desktop, and another only later on.
    function test_the_wallpaper_is_looked_at_once() {
        var item = createTemporaryQmlObject("import QtQuick; Rectangle { width: 40; height: 40; color: '#c04020' }", this)
        verify(!DesktopState.lookAt(7, null, 1000))
        verify(DesktopState.lookAt(7, item, 1000))
        verify(!DesktopState.lookAt(7, item, 1500))
        verify(DesktopState.lookAt(8, item, 1500), "another desktop")
        tryVerify(function () { return DesktopState.wallpaperColours[7] === "#c04020" }, 5000)
        verify(DesktopState.lookAt(7, item, 1000 + DesktopState.lookAgainAfter))
    }

    // Another wallpaper, or another look: the tint follows within seconds, not at the next look a minute later.
    Component { id: sceneC; WidgetScene {} }
    Component {
        id: deskC
        QtObject {
            id: desk
            property int id: 21
            property QtObject config: QtObject { signal valueChanged(string key, var value) }
            property Rectangle wallpaperGraphicsObject: Rectangle { parent: stage; width: 40; height: 40; color: "#c04020"; property QtObject configuration: desk.config }
        }
    }
    function test_a_new_wallpaper_is_seen_soon() {
        const desk = createTemporaryObject(deskC, this), scene = createTemporaryObject(sceneC, this, { desktop: desk })
        tryCompare(scene, "wallpaperColour", "#c04020", 5000)
        desk.wallpaperGraphicsObject.color = "#2040c0"
        desk.config.valueChanged("Image", "file:///new.jpg")
        tryCompare(scene, "wallpaperColour", "#2040c0", 5000, "another picture")
        desk.wallpaperGraphicsObject = createTemporaryQmlObject("import QtQuick; Rectangle { width: 40; height: 40; color: '#20a040' }", this)
        tryCompare(scene, "wallpaperColour", "#20a040", 5000, "another kind of wallpaper")
        desk.wallpaperGraphicsObject.color = "#a0a020"
        scene.renewed()
        // Nobody sees the widget: it looks when it is seen again.
        DesktopState.locked = true
        wait(1200)
        compare(scene.wallpaperColour, "#20a040")
        DesktopState.locked = false
        DesktopState.tasks.append(win(5000, true))
        tryCompare(scene, "wallpaperColour", "#a0a020", 5000)
    }

    // The name of a home network can lead to the home, so it follows the rule for titles.
    function test_the_network_name_is_hidden_like_a_title() {
        var w = createTemporaryObject(wifiC, this)
        compare(w.hiddenWhy, "off")
        compare(w.networkName, "")
        verify(w.state.on)
        w.hiddenWhy = ""
        compare(w.networkName, "Home-5G")
        w.hiddenWhy = "shared"
        compare(w.networkName, "")
    }
    function test_a_network_name_is_drawn_on_one_line() {
        var w = createTemporaryObject(wifiC, this)
        w.hiddenWhy = ""
        for (var i = 0; i < w.networks.count; i++)
            w.networks.setProperty(i, "Ssid", "Ho\u202Eme\n5G")
        compare(w.networkName, "Home 5G")
    }

    function test_what_an_app_sends_is_cut_and_cleaned() {
        compare(MediaMath.clean("a".repeat(1500000)).length, 300)
        compare(MediaMath.clean("  a\nb\tc\u0007d  "), "a b c d")
        compare(MediaMath.clean("x\u202egpj.exe\u2066y\u061c"), "xgpj.exey")
        compare(MediaMath.clean(undefined) + MediaMath.clean(null), "")
        // No half of a character at the end, and words that need a joiner keep it.
        compare(MediaMath.clean("a".repeat(299) + "\ud83c\udfb5"), "a".repeat(299))
        compare(MediaMath.clean("\u0645\u06cc\u200c\u0631\u0648\u0645"), "\u0645\u06cc\u200c\u0631\u0648\u0645")
        var m = createTemporaryObject(mediaC, this), p = m.player
        m.hiddenWhy = ""
        var players = Array.from(m.data).find(function (o) { return o.currentPlayer !== undefined })
        var long = { track: "t".repeat(5000), artist: "r".repeat(5000), identity: "i".repeat(5000), playbackStatus: p.playbackStatus }
        players.currentPlayer = long
        compare([m.title.length, m.artist.length, m.app.length], [300, 300, 300])
        long = { track: "\u202e", artist: "", identity: "Elisa", playbackStatus: p.playbackStatus }
        players.currentPlayer = long
        compare(m.title, "Elisa")
    }

    function test_how_often_a_countdown_looks() {
        // Seen: just after the shown second ends.
        compare(TimerMath.wait(25 * 60000, true), 1020)
        compare(TimerMath.wait(61300, true), 320)
        compare(TimerMath.wait(0, true), 20)
        // Not seen: when the time is up, at most half a minute away.
        compare(TimerMath.wait(25 * 60000, false), 30000)
        compare(TimerMath.wait(4000, false), 4020)
        compare(TimerMath.wait(0, false), 20)
        // A bar of 128 pixels moves by about a pixel.
        compare(MediaMath.barStep(0), 1000)
        compare(MediaMath.barStep(220 * 1000000), 1719)
        compare(MediaMath.barStep(3600 * 1000000), 10000)
    }
}
