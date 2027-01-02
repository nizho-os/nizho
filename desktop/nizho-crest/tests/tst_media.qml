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

    Player { id: fake }
    Stand { id: host; inside: true; look: lk; media: fake; wantOpen: true; p: 1; td: 32; playing.seen: false }
    Component { id: pageC; MediaPage { id: aPage; shell: host; frame: StandFrame { shell: host } } }
    Component { id: tabC; MediaTab { shell: host; frame: StandFrame { shell: host; p: 0 } } }
    function settle() { wait(60) }      // the words follow a moment later

    function init() {
        fake.available = true; fake.hidden = false; fake.hiddenWhy = ""; fake.playing = true; fake.art = ""; fake.icon = ""; fake.title = "La mer"; fake.artist = "Claude Debussy"
        fake.length = 538000000; fake.hasPosition = true
        fake.canPrevious = true; fake.canNext = true; fake.canToggle = true; fake.canSeek = true; fake.place = 106000000; fake.players = []; fake.calls = []
        host.dpr = 1; host.room = 2560; host.keyboardUsed = false; host.wantOpen = true; host.resting = false; host.countdown = null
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
        settle()
        var title = texts(tab)[0].parent
        compare(title.x + title.width, 252)
        for (var n = 1; n <= 3; n++) {
            host.dots = n
            compare(title.x + title.width, 150 - (14 * n - 6) / 2 - 12)
        }
        host.dots = 0
        compare(title.width, 208)
    }

    function shell_focus(page) { host.keyboardUsed = true; return page.focusFirst() }

    // A screen narrower than the full panel, such as 1440 x 900 at 200 % or 1366 x 768 at 150 %.
    function test_the_panel_fits_a_narrow_screen_data() {
        return [{ tag: "2560", room: 2560, half: 460 }, { tag: "1920", room: 1920, half: 421.5 }, { tag: "869", room: 869, half: 421.5 },
                { tag: "820", room: 820, half: 385 }, { tag: "720", room: 720, half: 335 }, { tag: "640", room: 640, half: 295 }]
    }
    function test_the_panel_fits_a_narrow_screen(data) {
        host.room = data.room
        var g = lk.geoFor(data.room)
        compare(g.openHalfW, data.half)
        verify(2 * (g.openHalfW + g.openShoulder) <= data.room, "wider than the screen")
        var states = [["", false], ["shared", true], ["off", true], ["unread", true]]
        for (var k = 0; k < states.length; k++) {
            fake.hiddenWhy = states[k][0]; fake.hidden = states[k][1]
            var page = createTemporaryObject(pageC, tc)
            compare(page.width, 2 * host.geo.openHalfW); fuzzyCompare(page.width * g.unit, 2 * data.half, 0.5)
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
        page.focusFirst()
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
        verify(shell_focus(page))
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
        verify(shell_focus(page))
        verify(button(page, "Next track").activeFocus, "the keyboard starts on a control that is there")
        fake.canNext = false
        compare(buttons(page).length, 0)
        verify(!page.focusFirst(), "nothing to press: the strip gets the keyboard")
        fake.hasPosition = false
        verify(!texts(page).some(function (t) { return t.visible && /^\d+:\d\d/.test(t.text) && t.text !== "8:58" }), "no place the player never told")
        verify(!seek(page).visible)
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
        verify(!texts(page).some(function (t) { return t.text === "One" }), "one player is not named")
        settle()
        var title = texts(page).filter(function (t) { return t.text === "La mer" && t.visible })[0]
        var top = function (t) { return t.mapToItem(page, 0, 0).y }
        compare(title.lineCount, 1)
        // V9: title 38 down, artist 90, times 174, each within a pixel
        var artist = texts(page).filter(function (t) { return t.text === "Claude Debussy" })[0]
        verify(Math.abs(top(title) - 38) <= 1, "title at " + top(title))
        verify(Math.abs(top(artist) + artist.height / 2 - 99) <= 1, "artist at " + top(artist))
        fake.title = "நிலா அது வானத்து மேலே ".repeat(8)
        settle()
        title = texts(page).filter(function (t) { return t.text === fake.title && t.visible })[0]
        compare(title.lineCount, 2)
        verify(title.truncated, "cut only after two lines")
        verify(top(title) >= 0 && top(title) + title.height + artist.height <= 142, "title and artist stay above the line: " + top(title) + " + " + title.height)
    }

    function seek(page) { return find(page, function (c) { return c.want !== undefined })[0] }
    // the line of V9 (147 down), one piece, darker where it is still to come; a knob on it
    function test_the_line() {
        var page = createTemporaryObject(pageC, tc), line = seek(page), at = function (v) { return v * line.width / 212 }
        verify(line.visible)
        compare(line.mapToItem(page, 0, line.middle).y, 147)
        compare(line.thick, 4)
        verify(texts(line).filter(function (t) { return t.visible }).every(function (t) { return t.mapToItem(page, 0, 0).y === 174 }), "the times where V9 has them")
        var knob = find(line, function (c) { return c.radius === 6 && c.width === 12 })[0]
        verify(knob.visible); verify(Math.abs(knob.x + 6 - line.width * 106 / 538) <= 0.5)
        var l = function (c) { return [c.r, c.g, c.b].map(function (v) { return v <= 0.03928 ? v / 12.92 : Math.pow((v + 0.055) / 1.055, 2.4) }).reduce(function (s, v, i) { return s + v * [0.2126, 0.7152, 0.0722][i] }, 0) + 0.05 }
        var a = l(lk.rail), b = l(lk.face), r = Math.max(a, b) / Math.min(a, b)
        verify(r >= 3 && r < 3.3, "the part to come stands out 3:1, not more: " + r)
        fake.canSeek = false
        verify(line.visible && !knob.visible)
        mouseClick(line, at(100), 12)
        compare(fake.calls.join(), "", "a player that cannot go there is not asked")
        verify(!line.activeFocusOnTab)
    }
    function test_seek_by_pointer() {
        var page = createTemporaryObject(pageC, tc), line = seek(page), at = function (v) { return v * line.width / 212 }
        // a pixel here is more than a second
        var sent = function (ms) { compare(fake.calls.length, 1); var a = fake.calls[0].split(" "); compare(a[0], "seek"); verify(Math.abs(a[1] - ms) <= 1300, a[1] + ", wanted " + ms) }
        var plate = function () { return texts(line).filter(function (t) { return Qt.colorEqual(t.color, lk.face) })[0] }
        mouseMove(line, at(106), 12)
        verify(plate().parent.visible); compare(plate().text, "4:29", "the time under the pointer")
        compare(line.thick, 6)
        fuzzyCompare(line.mapToItem(page, 0, line.upper + 3).y, 147, 0.01, "it grows to both sides")
        mouseClick(line, at(106), 12)
        sent(269000)
        // dragging: the player hears of it once, at the end
        fake.calls = []
        mousePress(line, at(10), 12)
        mouseMove(line, at(60), 12); mouseMove(line, at(150), 12); mouseMove(line, at(159), 12)
        compare(fake.calls.join(), ""); verify(Math.abs(line.share - 159 / 212) < 0.001, "the knob follows")
        var said = texts(line).map(function (t) { return t.text }); compare(said[0], page.clock(line.want), "and the time played with it: " + said)
        mouseMove(line, 900, 300)
        compare(line.share, 1, "not past the end")
        mouseMove(line, at(53), 12)
        mouseRelease(line, at(53), 12)
        sent(134500)
        // Escape puts it back, and closes nothing
        fake.calls = []
        mousePress(line, at(10), 12); mouseMove(line, at(190), 12)
        keyClick(Qt.Key_Escape)
        verify(!line.held)
        mouseMove(line, at(120), 12); verify(!line.held)
        mouseRelease(line, at(120), 12)
        compare(fake.calls.join(), "")
        // the next song comes while the knob is held
        mousePress(line, at(10), 12); mouseMove(line, at(190), 12)
        fake.title = "Another song"
        verify(!line.held)
        mouseRelease(line, at(190), 12)
        compare(fake.calls.join(), "", "the place was meant for the song before")
        mouseMove(tc, 700, 340)
        verify(!plate().parent.visible); compare(line.thick, 4)
    }
    function test_seek_by_keys() {
        var page = createTemporaryObject(pageC, tc), line = seek(page)
        line.forceActiveFocus()
        for (var i = 0; i < 3; i++) keyClick(Qt.Key_Right)
        compare(fake.calls.join(), "")
        tryCompare(fake.calls, "length", 1)
        compare(fake.calls.join(), "seek 121000", "three strokes are one jump of 15 s")
        verify(host.keyboardUsed)
        fake.place = 2e6; fake.positionChanged(); fake.calls = []
        keyClick(Qt.Key_Left); wait(200)
        compare(fake.calls.join(), "seek 0", "not before the start")
        compare(line.Accessible.role, Accessible.Slider)
    }

    QtObject {
        id: clock
        property bool running: true
        property bool paused: false
        property bool failed: false
        property int length: 1500
        property double end: 0
        property int rest: 1096
        property int asked: 0
        signal changed()
        function left() { asked++; return rest }
    }
    // While a timer runs its ring and its time stand in the place of pause; the title ends before them.
    function test_the_timer_in_the_tab() {
        fake.title = "A very long title that would run into the timer at the right side of the tab"
        host.countdown = clock
        var tab = createTemporaryObject(tabC, tc), said = function () { return texts(tab).filter(function (t) { return t.visible }).map(function (t) { return t.text }).join("|") }
        settle()
        compare(said(), fake.title + "|18:16")
        compare(buttons(tab).length, 0, "pause is on Home")
        var time = texts(tab)[1], title = texts(tab)[0].parent, end = function () { return time.mapToItem(tab, 0, 0).x + time.width }
        verify(end() <= 287 && end() >= 286, "13 px from the wall: " + end())
        var ring = find(tab, function (c) { return c.part !== undefined && c.width === 18 })
        compare(ring.length, 2, ring.join()); fuzzyCompare(ring[1].part, 1096 / 1500, 1e-6)
        var free = function () { return ring[0].mapToItem(tab, 0, 0).x - title.x - title.width }
        verify(free() >= 11.5 && free() < 14, "free before the ring: " + free())
        clock.rest = 3736; clock.length = 5400; clock.changed()
        compare(time.text, "1:02:16"); verify(end() <= 287 && free() >= 11.5 && free() < 14, end() + " " + free())
        clock.paused = true; clock.running = false; clock.changed()
        verify(Qt.colorEqual(ring[1].color, lk.ink2)); compare(tab.Accessible.description, "Timer paused")
        clock.asked = 0; wait(1200); compare(clock.asked, 0, "no clock while it is paused")
        clock.paused = false; clock.changed()
        compare(said(), fake.title); compare(buttons(tab).length, 1); compare(tab.Accessible.description, "")
        clock.running = true; clock.rest = 1096; clock.length = 1500; host.resting = true; clock.asked = 0
        wait(1200); compare(clock.asked, 0, "nor while the tab is put away")
    }

    function test_no_length_and_no_player() {
        fake.length = 0
        var page = createTemporaryObject(pageC, tc)
        verify(!seek(page).visible, "no line without a length")
        var words = function () { return texts(page).filter(function (t) { return t.visible && /set length/.test(t.text) }).map(function (t) { return t.text }).join() }
        compare(words(), "No set length")
        fake.players = [{ service: "a", name: "Radio app", current: true }]
        compare(words(), "no set length"); verify(texts(page).some(function (t) { return t.visible && t.text === "Radio app" }), "and from where")
        verify(!texts(page).some(function (t) { return t.visible && /^\d+:\d\d/.test(t.text) }), "and no time")
        fake.length = 538000000
        compare(words(), "")
        fake.available = false
        fake.canToggle = false; fake.canPrevious = false; fake.canNext = false
        compare(buttons(page).length, 0)
    }

    // A private Firefox session never reports to Crest (it gets no media player name), so with music
    // in it "No music playing" would be false. (What stands there: tst_home.qml.)
    function test_no_player_says_nothing_about_music() {
        fake.available = false; fake.title = ""; fake.artist = ""
        fake.canToggle = false; fake.canPrevious = false; fake.canNext = false
        var page = createTemporaryObject(pageC, tc)
        texts(page).forEach(function (t) { verify(!/No music|not playing|nothing is playing/i.test(t.text), t.text) })
    }

    // While the screen is shared or recorded, or Crest cannot tell, the tab and the page name
    // nothing, even if a title, an artist, pictures and player names were still handed to them.
    function test_nothing_is_named_while_hidden_data() {
        return [
            { tag: "shared", line: "The screen is shared or recorded" },
            { tag: "off", line: "The camera and microphone dots aren't running" },
            { tag: "unread", line: "Can't tell if the screen is shared" }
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
        settle()
        verify(named(page) === 2 && named(tab) === 1, "shown while nothing is hidden: " + named(page) + ", " + named(tab))
        compare(tab.Accessible.name, "Now playing: Secret title")

        fake.hiddenWhy = data.tag; fake.hidden = true
        compare(named(page), 0, "the page names nothing")
        compare(named(tab), 0, "the tab names nothing")
        ;[page, tab].forEach(function (i) { var g = i.frame.song; compare([g.title, g.artist, g.oldTitle, g.oldArtist, g.shownArt, g.cover.next, g.cover.shown].join(""), "", "nothing is kept") })
        verify(!/Secret/.test(tab.Accessible.name) && !/Secret/.test(JSON.stringify(texts(page).map(function (t) { return t.Accessible.name }))))
        compare(tab.Accessible.name, "Playing. Titles are hidden.")
        // what stays: the state in the tab, the reason in one line on the page, and the controls
        var words = texts(tab).filter(function (t) { return t.visible })
        compare(words.map(function (t) { return t.text }).join("|"), "Playing")
        var shown = texts(page).filter(function (t) { return t.visible })
        ;["Titles and names are hidden", data.line].forEach(function (line) {
            var it = shown.filter(function (t) { return t.text === line })[0]
            verify(it, line + " in " + shown.map(function (t) { return t.text }).join("|"))
            verify(!it.truncated, "all of it is readable: " + line)
        })
        compare(buttons(tab).map(function (b) { return b.label }).join(), "Pause")
        compare(buttons(page).map(function (b) { return b.label }).join(), "Previous track,Pause,Next track," + data.line)
        verify(!tab.frame.song.clock.running, "and the tab reads no position")
        fake.playing = false
        compare(tab.Accessible.name, "Paused. Titles are hidden.")
        fake.playing = true

        // two players: the switch stays, with numbers for names
        fake.players = [{ service: "a", name: "Secret One", current: true }, { service: "b", name: "Secret Two", current: false }]
        compare(named(page), 0, "no player names either")
        compare(buttons(page).map(function (b) { return b.label }).join(), "Previous track,Pause,Next track," + data.line + ",Player 1, shown,Player 2")
        mouseClick(button(page, "Player 2"))
        compare(fake.calls.join(), "select b")

        fake.hidden = false; fake.hiddenWhy = ""
        settle()
        verify(named(page) >= 4, "back: " + named(page))
        compare(named(tab), 1)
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
