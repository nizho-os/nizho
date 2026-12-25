import QtQuick
import QtTest
import "../qml/looks/nizho"

// The media tab and page on a stand-in for the media service: what they show for hostile or missing
// data, pointer and keyboard, names for screen readers, whole device pixels, no timer work at rest.
TestCase {
    id: tc
    name: "Media"
    visible: true
    when: windowShown
    width: 920
    height: 352

    Look { id: lk }

    QtObject {
        id: fake
        property bool available: true
        property bool hidden: false
        property string hiddenWhy: ""
        property bool playing: true
        property string title: "La mer"
        property string artist: "Claude Debussy"
        property string art: ""
        property string icon: ""
        property real length: 538000000
        property bool hasPosition: true
        property bool canPrevious: true
        property bool canNext: true
        property bool canToggle: true
        property var players: []
        property var calls: []
        property int reads: 0
        signal positionChanged()
        function position() { reads++; return 106000000 }
        function toggle() { calls.push("toggle") }
        function previous() { calls.push("previous") }
        function next() { calls.push("next") }
        function select(s) { calls.push("select " + s) }
    }

    QtObject {
        id: host
        readonly property var look: lk
        property real room: 1920        // how wide the screen is
        readonly property var geo: lk.geoFor(room)
        readonly property var media: fake
        property real dpr: 1
        property bool wantOpen: true
        property bool keyboardUsed: false
        property int overControls: 0
        property int dots: 0
        signal focusFirst()
    }

    Component { id: pageC; MediaPage { shell: host } }
    Component { id: tabC; MediaTab { shell: host } }

    function init() {
        fake.available = true; fake.hidden = false; fake.hiddenWhy = ""; fake.playing = true; fake.art = ""; fake.icon = ""; fake.title = "La mer"; fake.artist = "Claude Debussy"
        fake.length = 538000000; fake.hasPosition = true
        fake.canPrevious = true; fake.canNext = true; fake.canToggle = true; fake.players = []; fake.calls = []
        host.dpr = 1; host.room = 1920; host.keyboardUsed = false; host.wantOpen = true
    }

    // every item below `item` that passes `test`
    function find(item, test, out) {
        out = out || []
        for (var i = 0; i < item.children.length; i++) {
            var c = item.children[i]
            if (test(c)) out.push(c)
            find(c, test, out)
        }
        return out
    }
    function buttons(item) { return find(item, function (c) { return c.label !== undefined && c.visible }) }
    function button(item, label) { return buttons(item).filter(function (b) { return b.label === label })[0] }
    function texts(item) { return find(item, function (c) { return c.textFormat !== undefined && c.text !== "" }) }

    // camera, microphone and screen dots hang over the middle of the tab: the title keeps 12 px clear of them
    function test_the_title_ends_before_the_dots() {
        fake.title = "A very long title that would run under the dots in the middle of the tab"
        var tab = createTemporaryObject(tabC, tc)
        var title = texts(tab)[0]
        compare(title.x + title.width, 252)
        for (var n = 1; n <= 3; n++) {
            host.dots = n
            compare(title.x + title.width, 150 - (14 * n - 6) / 2 - 12)
        }
        host.dots = 0
        compare(title.width, 208)
    }

    function shell_focus() { host.keyboardUsed = true; host.focusFirst() }

    // A screen narrower than the full panel, such as 1440 x 900 at 200 % or 1366 x 768 at 150 %.
    function test_the_panel_fits_a_narrow_screen_data() {
        return [{ tag: "1920", room: 1920, half: 460 }, { tag: "960", room: 960, half: 460 }, { tag: "948", room: 948, half: 460 },
                { tag: "911", room: 911, half: 429 }, { tag: "720", room: 720, half: 334 }, { tag: "640", room: 640, half: 294 }]
    }
    function test_the_panel_fits_a_narrow_screen(data) {
        host.room = data.room
        compare(host.geo.openHalfW, data.half)
        verify(2 * (host.geo.openHalfW + host.geo.openShoulder) <= data.room, "wider than the screen")
        var states = [["", false], ["shared", true], ["off", true], ["unread", true]]
        for (var k = 0; k < states.length; k++) {
            fake.hiddenWhy = states[k][0]; fake.hidden = states[k][1]
            var page = createTemporaryObject(pageC, tc)
            compare(page.width, 2 * data.half)
            var seen = find(page, function (c) { return c.visible && c.width > 0 })
            verify(seen.length > 5)
            for (var i = 0; i < seen.length; i++) {
                var left = seen[i].mapToItem(page, 0, 0).x
                verify(left >= 0 && left + seen[i].width <= page.width + 0.01, seen[i] + " sticks out: " + left + " + " + seen[i].width)
            }
            var words = find(page, function (c) { return c.truncated !== undefined && c.visible })
            for (var j = 0; j < words.length; j++) verify(!words[j].truncated, data.tag + ": cut off: " + words[j].text)
            page.destroy()
        }
    }

    function test_every_player_text_is_plain() {
        fake.title = "<b>x</b><img src=\"http://example.invalid/a.png\">"
        fake.artist = "<a href='x'>y</a>"
        fake.players = [{ service: "a", name: "<i>a</i>", current: true }, { service: "b", name: "b", current: false }]
        var items = [createTemporaryObject(pageC, tc), createTemporaryObject(tabC, tc)]
        for (var k = 0; k < items.length; k++) {
            var list = texts(items[k])
            verify(list.length > 0)
            for (var i = 0; i < list.length; i++)
                compare(list[i].textFormat, Text.PlainText, list[i].text)
        }
    }

    function test_names_and_order_by_keyboard() {
        var page = createTemporaryObject(pageC, tc)
        var names = buttons(page).map(function (b) { return b.Accessible.name })
        compare(names.join(), "Previous track,Pause,Next track")
        for (var i = 0; i < 3; i++) compare(buttons(page)[i].Accessible.role, Accessible.Button)
        host.keyboardUsed = true
        host.focusFirst()
        verify(button(page, "Pause").activeFocus, "play or pause has the focus first")
        keyClick(Qt.Key_Space)
        keyClick(Qt.Key_Tab)
        verify(button(page, "Next track").activeFocus)
        keyClick(Qt.Key_Return)
        keyClick(Qt.Key_Backtab)
        keyClick(Qt.Key_Backtab)
        verify(button(page, "Previous track").activeFocus)
        keyClick(Qt.Key_Enter)
        compare(fake.calls.join(), "toggle,next,previous")
    }

    // Crest asks for the focus while the page is still faded out (not visible)
    function test_focus_asked_before_the_page_shows() {
        var page = createTemporaryObject(pageC, tc, { visible: false })
        shell_focus()
        page.visible = true
        tryVerify(function () { return button(page, "Pause").activeFocus })
    }

    function test_pointer_and_players() {
        fake.players = [{ service: "a", name: "One", current: true }, { service: "b", name: "Two", current: false }]
        var page = createTemporaryObject(pageC, tc)
        var two = button(page, "Player Two")
        verify(two, "a second player gets a control")
        mouseClick(two)
        mouseClick(button(page, "Next track"))
        compare(fake.calls.join(), "select b,next")
        fake.players = [{ service: "a", name: "One", current: true }]
        verify(!button(page, "Player Two"), "one player: no switcher")
        fake.canNext = false
        verify(!button(page, "Next track"), "no control for what the player cannot do")
    }

    function test_only_what_the_player_offers() {
        var page = createTemporaryObject(pageC, tc), tab = createTemporaryObject(tabC, tc, { y: 400 })
        fake.canToggle = false; fake.canPrevious = false
        compare(buttons(page).map(function (b) { return b.label }).join(), "Next track")
        compare(buttons(tab).length, 0)
        shell_focus()
        verify(button(page, "Next track").activeFocus, "the keyboard starts on a control that is there")
        fake.canNext = false
        compare(buttons(page).length, 0)
        fake.hasPosition = false
        verify(!texts(page).some(function (t) { return t.visible && /^\d+:\d\d/.test(t.text) && t.text !== "8:58" }), "no place the player never told")
        verify(!find(page, function (c) { return c.known !== undefined })[0].visible)
    }

    function test_tab_button_does_not_hold_after_leaving() {
        var tab = createTemporaryObject(tabC, tc)
        var b = button(tab, "Pause")
        mouseMove(b, b.width / 2, b.height / 2)
        tryCompare(host, "overControls", 1)
        mouseMove(tc, 600, 200)
        tryCompare(host, "overControls", 0)
        mouseClick(b)
        compare(fake.calls.join(), "toggle")
    }

    // without a cover the tile takes its place and the words stay where they were
    function test_no_cover_and_long_titles() {
        fake.players = [{ service: "a", name: "One", current: true }]
        var page = createTemporaryObject(pageC, tc)
        var tile = find(page, function (c) { return c.radius !== undefined && c.width === 404 })[0]
        verify(tile && tile.visible, "a tile the size of the cover")
        verify(texts(page).some(function (t) { return t.text === "One" && t.visible }), "the player is named in the strip")
        var title = texts(page).filter(function (t) { return t.text === "La mer" })[0]
        compare(title.lineCount, 1)
        fake.title = "நிலா அது வானத்து மேலே ".repeat(8)
        title = texts(page).filter(function (t) { return t.text === fake.title })[0]
        compare(title.lineCount, 2)
        verify(title.truncated, "cut only after two lines")
        verify(title.y >= 0 && title.y + title.height + 28 <= 176, "title and artist stay above the line: " + title.y + " + " + title.height)
    }

    function test_no_length_and_no_player() {
        fake.length = 0
        var page = createTemporaryObject(pageC, tc)
        var bar = find(page, function (c) { return c.known !== undefined })[0]
        verify(!bar.visible, "no line without a length")
        fake.available = false
        fake.canToggle = false; fake.canPrevious = false; fake.canNext = false
        compare(buttons(page).length, 0)
    }

    // A private Firefox session never reports to Crest (it gets no media player name), so with music
    // in it "No music playing" would be false. The page says what it can know.
    function test_no_player_says_only_what_is_true() {
        fake.available = false; fake.title = ""; fake.artist = ""
        fake.canToggle = false; fake.canPrevious = false; fake.canNext = false
        var page = createTemporaryObject(pageC, tc)
        var shown = texts(page).filter(function (t) { return t.visible })
        compare(shown.map(function (t) { return t.text }).join("|"),
                "No player to show|Music apps that report to the desktop show up here. A private Firefox session does not.")
        for (var i = 0; i < shown.length; i++) {
            verify(!shown[i].truncated, "all of it is readable: " + shown[i].text)
            verify(!/No music|not playing|nothing is playing/i.test(shown[i].text))
        }
        verify(shown[1].y + shown[1].height <= 284, "inside the page")
    }

    // While the screen is shared or recorded, or Crest cannot tell, the tab and the page name
    // nothing, even if a title, an artist, pictures and player names were still handed to them.
    function test_nothing_is_named_while_hidden_data() {
        return [
            { tag: "shared", title: "Hidden while the screen is shared or recorded", line: "Title and cover come back shortly after." },
            { tag: "off", title: "Titles are hidden", line: "Crest can't tell if the screen is shared: Camera and microphone dots aren't running." },
            { tag: "unread", title: "Titles are hidden", line: "Crest can't tell if the screen is shared: the camera and microphone dots have no reading." }
        ]
    }
    function test_nothing_is_named_while_hidden(data) {
        fake.title = "Secret title"; fake.artist = "Secret artist"
        fake.art = "image://none/cover"; fake.icon = "image://none/icon"
        fake.players = [{ service: "a", name: "Secret One", current: true }]
        var page = createTemporaryObject(pageC, tc), tab = createTemporaryObject(tabC, tc, { y: 400 })
        var named = function (item) {
            return texts(item).filter(function (t) { return /Secret/.test(t.text) }).length
                + find(item, function (c) { return c.label !== undefined && /Secret/.test(c.label + c.text + c.Accessible.name) }).length
        }
        var pictures = function (item) { return find(item, function (c) { return c.sourceSize !== undefined && c.source.toString() !== "" }).length }
        verify(named(page) === 3 && named(tab) === 1, "shown while nothing is hidden: " + named(page) + ", " + named(tab))
        verify(pictures(page) > 0 && pictures(tab) > 0)
        compare(tab.Accessible.name, "Now playing: Secret title")

        fake.hiddenWhy = data.tag; fake.hidden = true
        compare(named(page), 0, "the page names nothing")
        compare(named(tab), 0, "the tab names nothing")
        compare(pictures(page), 0, "no cover and no app icon on the page")
        compare(pictures(tab), 0, "no cover and no app icon in the tab")
        verify(!/Secret/.test(tab.Accessible.name) && !/Secret/.test(JSON.stringify(texts(page).map(function (t) { return t.Accessible.name }))))
        compare(tab.Accessible.name, "Playing. Titles are hidden.")
        // what stays: the state in the tab, the reason in one line on the page, and the controls
        var words = texts(tab).filter(function (t) { return t.visible })
        compare(words.map(function (t) { return t.text }).join("|"), "Playing")
        var shown = texts(page).filter(function (t) { return t.visible && !/^\d+:\d\d/.test(t.text) })
        compare(shown.map(function (t) { return t.text }).join("|"), data.title + "|" + data.line)
        for (var i = 0; i < shown.length; i++) verify(!shown[i].truncated, "all of it is readable: " + shown[i].text)
        compare(buttons(tab).map(function (b) { return b.label }).join(), "Pause")
        compare(buttons(page).map(function (b) { return b.label }).join(), "Previous track,Pause,Next track")
        verify(!find(tab, function (c) { return c.known !== undefined })[0].visible, "no progress line in the tab")
        fake.reads = 0
        wait(700)
        compare(fake.reads, 0, "and the tab reads no position")
        fake.playing = false
        compare(tab.Accessible.name, "Paused. Titles are hidden.")
        fake.playing = true

        // two players: the switch stays, with numbers for names
        fake.players = [{ service: "a", name: "Secret One", current: true }, { service: "b", name: "Secret Two", current: false }]
        compare(named(page), 0, "no player names either")
        compare(buttons(page).map(function (b) { return b.label }).join(), "Previous track,Pause,Next track,Player 1, shown,Player 2")
        mouseClick(button(page, "Player 2"))
        compare(fake.calls.join(), "select b")

        fake.hidden = false; fake.hiddenWhy = ""
        verify(named(page) >= 4, "back: " + named(page))
        compare(named(tab), 1)
        verify(pictures(tab) > 0)
    }

    // a screen reader hears "Paused" during the time the tab stays after a pause
    function test_tab_says_paused_when_paused() {
        var tab = createTemporaryObject(tabC, tc)
        compare(tab.Accessible.name, "Now playing: La mer")
        fake.playing = false
        compare(tab.Accessible.name, "Paused: La mer")
    }

    // the line reads the position only while it is on screen, playing, with a length
    function test_no_timer_at_rest() {
        var page = createTemporaryObject(pageC, tc)
        var cases = [function () { fake.playing = false }, function () { host.wantOpen = false }, function () { fake.hasPosition = false }]
        for (var i = 0; i < cases.length; i++) {
            fake.playing = true; host.wantOpen = true; fake.hasPosition = true; fake.length = 3000000
            cases[i]()
            fake.reads = 0
            wait(700)
            compare(fake.reads, 0, "case " + i)
        }
        fake.playing = true; host.wantOpen = true; fake.hasPosition = true; fake.length = 3000000
        fake.reads = 0
        tryVerify(function () { return fake.reads > 0 }, 1500)
    }

    // without a length the page's time still counts; the tab has nothing to move
    function test_no_length_counts_on_the_page_only() {
        fake.length = 0
        var tab = createTemporaryObject(tabC, tc)
        fake.reads = 0
        wait(700)
        compare(fake.reads, 0, "tab")
        tab.destroy()
        createTemporaryObject(pageC, tc)
        fake.reads = 0
        tryVerify(function () { return fake.reads > 0 }, 1500)
    }

    function test_controls_on_device_pixels() {
        var scales = [1, 1.25, 1.5, 2]
        for (var k = 0; k < scales.length; k++) {
            host.dpr = scales[k]
            var items = [createTemporaryObject(pageC, tc), createTemporaryObject(tabC, tc)]
            for (var n = 0; n < items.length; n++) {
                var list = buttons(items[n]).concat(find(items[n], function (c) { return c.known !== undefined }))
                for (var i = 0; i < list.length; i++) {
                    var p = list[i].mapToItem(items[n], 0, 0)
                    var v = [p.x, p.y, list[i].width, list[i].height]
                    for (var j = 0; j < 4; j++)
                        verify(Math.abs(v[j] * scales[k] - Math.round(v[j] * scales[k])) < 1e-6,
                               "scale " + scales[k] + " item " + i + " value " + v[j])
                }
                items[n].destroy()
            }
        }
    }
}
