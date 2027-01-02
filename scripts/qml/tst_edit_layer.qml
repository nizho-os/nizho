// Edit mode of the desktop's widgets (desktop/plasma-desktop-edit): the grid, moving, sizes, the panel and the keys,
// on a stand-in desktop.
import QtQuick
import QtTest
import "../../desktop/plasma-desktop-edit"
import "../../desktop/plasma-desktop-edit/EditGrid.js" as Grid
import "../../desktop/plasma-desktop-edit/Catalog.js" as Catalog
import "../../desktop/nizho-ribbon-dock/qml/Ribbon.js" as Ribbon

Item {
    id: screen
    width: 1440; height: 864

    Component {
        id: widget
        Rectangle { color: "gray" }
    }
    QtObject {
        id: board
        property var entries: []
        property var log: []
        property int number: 0
        // The next ones stay away for a moment, as Plasma needs one to make a widget.
        property bool slow: false
        property var waiting: []
        // The files on the desktop.
        property var icons: []
        function files() { return icons }
        function put(plugin, name, size, x, y) {
            var d = Grid.dims(size)
            var i = widget.createObject(desktop, { x: x, y: y, width: d.width, height: d.height })
            entries = entries.concat([{ id: ++number, item: i, plugin: plugin, name: name, sizes: Catalog.sizesOf(plugin), size: size }])
            return i
        }
        function lift(item) { log.push("lift") }
        function move(item, x, y) { item.x = x; item.y = y }
        function place(item, r) { item.x = r.x; item.y = r.y; item.width = r.width; item.height = r.height; log.push("place") }
        function resize(entry, size, r) {
            place(entry.item, r)
            entries = entries.map(function (e) { return e.item === entry.item ? Object.assign({}, e, { size: size }) : e })
        }
        function remove(item) { entries = entries.filter(function (e) { return e.item !== item }); item.destroy() }
        function add(plugin, size, r) { if (slow) waiting.push([plugin, plugin, size, r.x, r.y]); else put(plugin, plugin, size, r.x, r.y) }
    }
    Item { id: desktop; anchors.fill: parent }
    // The desktop behind: a key that gets here opens Plasma's own search, which ends the editing.
    Keys.onPressed: tc.escaped++
    Loader { id: stage; anchors.fill: parent; active: false; focus: true
             sourceComponent: EditLayer { desk: board; dockRoom: 88; dockTop: 99; focus: true; onFinished: tc.ended++ } }

    TestCase {
        id: tc
        name: "EditLayer"
        when: windowShown
        property int ended: 0
        property int escaped: 0
        property var sheet
        property var clock
        property var battery

        function init() {
            ended = 0; escaped = 0
            board.entries.forEach(function (e) { e.item.destroy() })
            board.entries = []
            board.icons = []
            clock = board.put("org.nizho.widget.clock", "Clock", "S", 16, 16)
            battery = board.put("org.nizho.widget.battery", "Battery", "S", 192, 16)
            stage.active = false; stage.active = true
            sheet = stage.item
            sheet.start()
            wait(0)
            verify(chip("search").activeFocus, "a word can be typed at once")
            frame(0).forceActiveFocus()
        }
        function test_typing_goes_to_the_search_and_never_to_the_desktop() {
            chip("search").forceActiveFocus()
            keyClick(Qt.Key_W); keyClick(Qt.Key_O); compare(chip("search").text, "wo")
            // Also while a widget, the list or the button is selected.
            ;["frame", "list", "done"].forEach(function (name) {
                chip("search").text = "b"
                if (name === "frame") frame(1).forceActiveFocus(); else chip(name).forceActiveFocus()
                keyClick(Qt.Key_A)
                verify(chip("search").activeFocus, name); compare(chip("search").text, "ba", name)
            })
            compare(chip("panel").found.map(function (w) { return w.name }), ["Battery"])
            // Keys that do nothing here do nothing to the files on the desktop behind either.
            chip("search").text = ""
            keyClick(Qt.Key_Delete); keyClick(Qt.Key_Backspace); keyClick(Qt.Key_Left); keyClick(Qt.Key_F2)
            frame(0).forceActiveFocus()
            keyClick(Qt.Key_A, Qt.ControlModifier); keyClick(Qt.Key_F2)
            compare(chip("search").text, ""); compare(board.entries.length, 2); compare(escaped, 0)
        }
        function at(item) { return [item.x, item.y, item.width, item.height].join(",") }
        function crossAt(i) {
            var ground = findChild(sheet, "ground")
            return Array.from(ground.children).filter(function (c) { return c.objectName === "cross" })[i]
        }
        function frame(i) { return sheet.frames()[i] }
        function chip(name) { return findChild(sheet, name) }

        function test_the_grid_stands_where_it_is_drawn() {
            compare(Grid.crosses({ width: 560, height: 400 }).map(function (c) { return c.x + "," + c.y }),
                    ["184,200", "376,200"])
            // No cross under a remove button or a corner, the panel or the line with the keys.
            var shown = 0
            for (var i = 0; ; i++) {
                var c = crossAt(i)
                if (!c) break
                if (!c.visible) continue
                shown++
                verify(!sheet.buttonPoints.some(function (p) { return Math.abs(c.x - p.x) < 20 && Math.abs(c.y - p.y) < 20 }))
                verify(c.x < sheet.panelBox.x - 8)
            }
            verify(shown > 8)
        }
        // The cells from the top and from the dock meet in the lower rows; no cross may stand on a card there.
        function test_no_cross_on_a_card() {
            var c = null
            for (var i = 0; crossAt(i); i++)
                if (crossAt(i).visible && crossAt(i).y > 400) { c = crossAt(i); break }
            verify(c)
            clock.x = c.x - 2; clock.y = c.y - 70
            tryCompare(c, "visible", false)
        }
        function test_arrows_move_the_selected_widget_by_one_cell() {
            verify(frame(0).activeFocus)
            keyClick(Qt.Key_Down); compare(at(clock), "16,192,160,160")
            keyClick(Qt.Key_Up); compare(at(clock), "16,16,160,160")
            // The cell to the right is taken: over it, to the next free one.
            keyClick(Qt.Key_Right); compare(at(clock), "368,16,160,160")
            keyClick(Qt.Key_Up); compare(at(clock), "368,16,160,160", "it stays on the screen")
        }
        function test_a_widget_between_cells_goes_to_the_next_one() {
            clock.x = 100; clock.y = 300
            keyClick(Qt.Key_Left); compare(at(clock), "16,192,160,160")
        }
        function test_shift_and_arrows_change_the_size() {
            keyClick(Qt.Key_Down)
            keyClick(Qt.Key_Right, Qt.ShiftModifier); compare(at(clock), "16,192,336,160")
            compare(board.entries[0].size, "M")
            verify(frame(0).activeFocus, "still selected")
            keyClick(Qt.Key_Down, Qt.ShiftModifier); compare(at(clock), "16,192,336,160", "a clock has no large size")
            keyClick(Qt.Key_Left, Qt.ShiftModifier); compare(at(clock), "16,192,160,160")
        }
        function test_a_grown_widget_makes_room_for_itself() {
            keyClick(Qt.Key_Right, Qt.ShiftModifier)
            compare(at(clock), "16,192,336,160", "beside it is the battery")
            compare(at(battery), "192,16,160,160")
        }
        function test_delete_removes_and_selects_the_next() {
            keyClick(Qt.Key_Delete)
            compare(board.entries.map(function (e) { return e.name }), ["Battery"])
            verify(frame(0).activeFocus)
            keyClick(Qt.Key_Delete)
            compare(board.entries.length, 0)
            verify(chip("list").activeFocus)
        }
        function test_dragging_shows_where_it_lands() {
            mousePress(frame(1), 80, 80)
            mouseMove(frame(1), 100, 100); mouseMove(sheet, 480, 130)
            verify(sheet.moving !== null)
            var t = chip("target")
            verify(t.visible); compare([t.x, t.y, t.width, t.height], [368, 16, 160, 160])
            mouseRelease(sheet, 480, 130)
            compare(at(battery), "368,16,160,160")
            verify(!t.visible)
        }
        function test_esc_puts_a_dragged_widget_back_and_then_ends() {
            mousePress(frame(1), 80, 80)
            mouseMove(frame(1), 120, 120); mouseMove(sheet, 600, 500)
            keyClick(Qt.Key_Escape)
            compare(at(battery), "192,16,160,160"); compare(ended, 0)
            mouseMove(sheet, 700, 500); mouseRelease(sheet, 700, 500)
            compare(at(battery), "192,16,160,160", "the rest of the drag does nothing")
            keyClick(Qt.Key_Escape); compare(ended, 1)
        }
        function test_dragging_a_corner_goes_to_the_nearest_size() {
            var corner = findChild(frame(1), "corner")
            frame(1).forceActiveFocus(); verify(corner.visible)
            mousePress(corner, 12, 12); mouseMove(corner, 60, 14); mouseMove(corner, 130, 14)
            compare(chip("target").width, 336)
            mouseRelease(corner, 130, 14)
            compare(at(battery), "192,16,336,160"); compare(board.entries[1].size, "M")
        }
        // ---- the corners ----
        function test_the_distance_is_the_same_from_every_side_data() {
            return [[1366, 768], [1440, 900], [1536, 864], [1707, 960], [1920, 1080], [2560, 1440]].map(function (s) { return { tag: s.join("x"), w: s[0], h: s[1] } })
        }
        function test_the_distance_is_the_same_from_every_side(d) {
            [d.w, d.h - 48 - Grid.dockTop(d.h)].forEach(function (length) {
                [160, 336].forEach(function (size) {
                    var at = Grid.starts(length, size)
                    compare(at[0], Grid.edge); compare(at[at.length - 1], length - Grid.edge - size)
                    // From each end the cells are a card and a gap apart.
                    at.forEach(function (p) {
                        var fromEnd = length - Grid.edge - size - p
                        verify((p - Grid.edge) % 176 === 0 || fromEnd % 176 === 0, p + " in " + length)
                    })
                })
            })
        }
        function test_the_margin_is_the_gap_and_ends_above_the_dock() {
            compare(Grid.edge, Grid.gap)
            // the grid knows the dock's own rule for its size, on every screen
            for (var h = 600; h <= 2400; h++) {
                var top = Ribbon.context(Ribbon.sizeFor(h), 1, 1440, h, 0, 8, false, true, 0, null).top
                verify(Math.abs((h - top) - Grid.dockTop(h)) <= 1, "the dock is " + (h - top) + " high on a screen of " + h)
            }
        }
        function test_the_keys_make_way_for_a_widget_below() {
            verify(chip("keys").visible)
            clock.y = sheet.area.height - 16 - 160
            verify(!chip("keys").visible)
            clock.x = 1000
            verify(chip("keys").visible)
        }
        function test_the_far_corner_by_keys() {
            for (var i = 0; i < 12; i++) keyClick(Qt.Key_Right)
            for (i = 0; i < 8; i++) keyClick(Qt.Key_Down)
            compare(clock.x + clock.width, sheet.area.width - Grid.edge)
            compare(clock.y + clock.height, sheet.area.height - Grid.edge)
            // It grows away from its corner.
            keyClick(Qt.Key_Right, Qt.ShiftModifier)
            compare(clock.width, 336); compare(clock.x + clock.width, sheet.area.width - Grid.edge)
        }
        function test_a_group_grows_past_the_middle() {
            clock.y = 192
            var third = board.put("org.nizho.widget.media", "Media", "S", 16, 16)
            var r = Grid.nearest({ x: 30, y: 400, width: 160, height: 160 }, sheet.area, sheet.others(frame(1)))
            compare([r.x, r.y], [16, 368], "beside the group, not on the cells that count from the bottom")
            r = Grid.nearest({ x: 400, y: 400, width: 160, height: 160 }, sheet.area, sheet.others(frame(1)))
            compare(r.y, sheet.area.height - Grid.edge - 160 - 176, "away from the group: from the nearer edge")
        }
        function test_a_widget_off_the_grid_gets_neighbours_in_line() {
            clock.x = 32; clock.y = 32; battery.x = 1200
            var r = Grid.nearest({ x: 24, y: 200, width: 336, height: 160 }, sheet.area, sheet.others(frame(1)))
            compare([r.x, r.y], [32, 208])
        }
        function test_a_widget_without_sizes_has_no_corner() {
            board.put("org.kde.plasma.folder", "Folder View", "L", 24, 376)
            var f = frame(2); f.forceActiveFocus()
            verify(!findChild(f, "corner").visible); verify(findChild(f, "remove").visible)
            keyClick(Qt.Key_Right, Qt.ShiftModifier); compare(f.width, 336)
        }
        function test_the_panel_adds_with_enter() {
            mouseClick(chip("chip-TimerView-M"))
            verify(Qt.colorEqual(chip("chip-TimerView-M").border.color, sheet.look.t.edgeh), "the chosen size is marked")
            compare(chip("panel").entry.name, "Timer"); compare(chip("panel").size, "M")
            keyClick(Qt.Key_Return)
            compare(at(board.entries[2].item), "192,192,336,160")
            compare(board.entries[2].plugin, "org.nizho.widget.timer")
        }
        function test_the_panel_by_keys() {
            chip("search").forceActiveFocus()
            keyClick(Qt.Key_C); keyClick(Qt.Key_A); keyClick(Qt.Key_L)
            compare(chip("panel").found.map(function (w) { return w.name }), ["Calendar"])
            keyClick(Qt.Key_Down); verify(chip("list").activeFocus)
            keyClick(Qt.Key_Right); keyClick(Qt.Key_Right); compare(chip("panel").size, "L")
            keyClick(Qt.Key_Return)
            compare(board.entries[2].size, "L")
            chip("search").text = "zzz"
            compare(chip("panel").entry, null); keyClick(Qt.Key_Return); compare(board.entries.length, 3)
        }
        // ---- the panel makes way ----
        function overPanel() { return Qt.point(sheet.panelBox.x + 200, 200) }
        function test_a_dragged_widget_reaches_the_cells_behind_the_panel_data() {
            return [{ tag: "motion", still: false }, { tag: "less motion", still: true }]
        }
        function test_a_dragged_widget_reaches_the_cells_behind_the_panel(d) {
            sheet.still = d.still
            var p = overPanel(), panel = chip("panel"), home = panel.x
            mousePress(frame(1), 80, 80); mouseMove(frame(1), 100, 100); mouseMove(sheet, p.x, p.y)
            verify(sheet.away)
            if (d.still) compare(panel.x, sheet.width + 12, "gone at once")
            tryVerify(function () { return panel.x >= sheet.width })
            verify(!chip("keys").visible)
            var t = chip("target")
            verify(t.visible); verify(t.x + t.width > sheet.panelBox.x, "a cell behind the panel")
            mouseRelease(sheet, p.x, p.y)
            verify(battery.x + 160 > home)
            // It comes back, on the side where it does not cover the widget.
            verify(!sheet.away); verify(sheet.panelLeft)
            tryCompare(panel, "x", 12); tryCompare(panel, "opacity", 1)
        }
        function test_the_panel_comes_back_to_its_side() {
            var home = chip("panel").x
            mousePress(frame(1), 80, 80); mouseMove(frame(1), 100, 100); mouseMove(sheet, 500, 400)
            tryVerify(function () { return chip("panel").x >= sheet.width })
            keyClick(Qt.Key_Escape)
            mouseRelease(sheet, 500, 400)
            tryCompare(chip("panel"), "x", home); verify(!sheet.panelLeft)
        }
        function test_out_of_the_panel_and_over_its_place() {
            var a = chip("previewArea"), p = overPanel()
            mousePress(a, 40, 40); mouseMove(a, 60, 60)
            verify(!sheet.away, "still over the panel"); verify(!chip("target").visible)
            mouseMove(sheet, 640, 420); verify(sheet.away)
            mouseMove(sheet, p.x, p.y); verify(chip("target").x + 336 > sheet.panelBox.x)
            mouseRelease(sheet, p.x, p.y)
            compare(board.entries.length, 3); verify(board.entries[2].item.x + 336 > sheet.panelBox.x)
        }
        function test_every_cell_is_reached_by_keys_data() {
            return [[1366, 768], [1440, 900], [1707, 960], [1920, 1080], [2560, 1440]].map(function (s) { return { tag: s.join("x"), w: s[0], h: s[1] } })
        }
        function test_every_cell_is_reached_by_keys(d) {
            var area = { width: d.w, height: d.h - 48 - Grid.dockTop(d.h) }
            var others = [{ x: 16, y: 16, width: 160, height: 160 }, { x: 192, y: 16, width: 336, height: 160 }, { x: d.w - 176, y: 192, width: 160, height: 160 }]
            ;["S", "M", "L"].forEach(function (s) {
                var all = Grid.cells(Grid.dims(s), area, others), seen = {}, todo = [all[0]]
                function key(c) { return c.x + "," + c.y }
                seen[key(all[0])] = true
                while (todo.length > 0) {
                    var c = todo.pop()
                    ;[[1, 0], [-1, 0], [0, 1], [0, -1]].forEach(function (a) {
                        var n = Grid.step(c, a[0], a[1], area, others)
                        if (n && !seen[key(n)]) { seen[key(n)] = true; todo.push(n) }
                    })
                }
                // A cell with another one less than a gap away counts as reached with it.
                all.forEach(function (c) {
                    verify(Object.keys(seen).some(function (k) { var p = k.split(","); return Math.abs(p[0] - c.x) <= 16 && Math.abs(p[1] - c.y) <= 16 }), s + " at " + key(c))
                })
            })
        }
        function test_the_preview_is_dragged_out() {
            var a = chip("previewArea")
            mousePress(a, 40, 40); mouseMove(a, 60, 60); mouseMove(sheet, 640, 420)
            verify(chip("ghost").visible); verify(chip("target").visible)
            mouseRelease(sheet, 640, 420)
            compare(board.entries.length, 3)
            var added = board.entries[2].item
            verify(Grid.starts(sheet.area.width, 336).indexOf(added.x) >= 0); verify(Grid.starts(sheet.area.height, 160).indexOf(added.y) >= 0)
            // Let go over the panel: nothing is added.
            mousePress(a, 40, 40); mouseMove(a, 60, 60); mouseRelease(a, 70, 70)
            compare(board.entries.length, 3)
        }
        // ---- where an added widget goes ----
        function add(plugin, size) { sheet.addWidget("org.nizho.widget." + plugin, size); return at(board.entries[board.entries.length - 1].item) }
        function test_added_ones_go_down_and_then_across() {
            sheet.removeWidget(frame(1))
            compare(add("battery", "S"), "16,192,160,160")
            compare(add("media", "M"), "16,368,336,160")
            compare(add("world", "S"), "16,544,160,160")
            // The column is full: the next one, from the top, where there is room.
            compare(add("timer", "S"), "192,16,160,160")
            compare(add("power", "S"), "192,192,160,160")
            compare(add("privacy", "S"), "192,544,160,160")
            compare(add("analog", "S"), "368,16,160,160")
        }
        function test_they_go_to_the_group_of_the_last_one_data() {
            return [{ tag: "right", x: 1264, y: 16, first: "1264,192,160,160", second: "1088,368,336,160" },
                    { tag: "bottom right", x: 1264, y: 589, first: "1264,413,160,160", second: "1088,237,336,160" },
                    { tag: "bottom", x: 16, y: 589, first: "16,413,160,160", second: "16,237,336,160" }]
        }
        function test_they_go_to_the_group_of_the_last_one(d) {
            // On the left side of the panel, so its cells are free.
            sheet.panelLeft = d.x > 800
            board.put("org.nizho.widget.media", "Media", "S", d.x, d.y)
            compare(add("timer", "S"), d.first); compare(add("world", "M"), d.second)
        }
        function test_never_under_the_panel_or_the_dock_or_another() {
            for (var i = 0; i < 40; i++)
                sheet.addWidget("org.nizho.widget.battery", i % 3 === 0 ? "M" : "S")
            verify(sheet.notice !== "", "full: it says so")
            var n = board.entries.length
            sheet.addWidget("org.nizho.widget.battery", "S"); compare(board.entries.length, n)
            board.entries.forEach(function (e, a) {
                verify(e.item.y + e.item.height <= sheet.area.height - 16, "above the dock"); verify(e.item.y >= 16)
                board.entries.slice(a + 1).forEach(function (o) { verify(!Grid.overlaps(sheet.plain(e.item), sheet.plain(o.item))) })
            })
            compare(Grid.cells(Grid.dims("S"), sheet.area, sheet.others(null)).length, 0, "really full, behind the panel too")
        }
        // ---- files on the desktop ----
        readonly property var column: [6, 126, 246, 366].map(function (y) { return { x: 1336, y: y, width: 98, height: 108 } })
        function clear() {
            return board.entries.every(function (e) { return !board.icons.some(function (f) { return Grid.overlaps(sheet.plain(e.item), f) }) })
        }
        function test_an_added_widget_covers_no_file() {
            board.icons = column.concat([{ x: 16, y: 200, width: 98, height: 108 }])
            sheet.panelLeft = true
            for (var i = 0; i < 40; i++)
                sheet.addWidget("org.nizho.widget.battery", i % 3 === 0 ? "M" : "S")
            verify(board.entries.length > 10); verify(clear()); verify(sheet.notice !== "")
        }
        function test_a_dragged_widget_covers_no_file() {
            board.icons = column
            mousePress(sheet, 96, 60); mouseMove(sheet, 120, 90); mouseMove(sheet, 1360, 60); mouseMove(sheet, 1361, 61)
            verify(sheet.target); verify(!column.some(function (f) { return Grid.overlaps(sheet.target, f) }), "the outline: " + at(sheet.target))
            mouseRelease(sheet, 1361, 61)
            verify(clear(), at(clock)); verify(clock.x > 900, "beside the files: " + at(clock))
        }
        function test_the_keys_go_round_the_files() {
            board.icons = column
            sheet.panelLeft = true
            clock.x = 1088
            frame(0).forceActiveFocus()
            for (var i = 0; i < 3; i++) { keyClick(Qt.Key_Right); verify(clear(), at(clock)) }
            for (i = 0; i < 4; i++) { keyClick(Qt.Key_Down); verify(clear(), at(clock)) }
            for (i = 0; i < 3; i++) keyClick(Qt.Key_Right)
            verify(clear()); compare(at(clock), "1264,589,160,160", "below them")
        }
        function test_a_larger_size_covers_no_file() {
            board.icons = [{ x: 352, y: 20, width: 98, height: 108 }]
            frame(1).forceActiveFocus()
            keyClick(Qt.Key_Right, Qt.ShiftModifier)
            compare(battery.width, 336); verify(clear(), at(battery))
        }
        function test_files_everywhere() {
            board.icons = [{ x: 0, y: 0, width: 1440, height: 864 }]
            mousePress(sheet, 96, 60); mouseMove(sheet, 120, 90); mouseMove(sheet, 700, 400); mouseRelease(sheet, 700, 400)
            compare(at(clock), "16,16,160,160", "it goes back"); verify(sheet.notice !== "", "and says why")
        }
        function test_the_panel_moves_when_only_its_cells_are_free() {
            board.put("org.kde.plasma.folder", "Big", "L", 16, 200)
            var big = board.entries[2].item
            big.width = 1000; big.height = 549
            clock.width = 1000; battery.destroy(); board.entries = board.entries.filter(function (e) { return e.item !== battery })
            verify(!sheet.panelLeft)
            var got = add("timer", "S").split(",")
            verify(sheet.panelLeft); verify(Number(got[0]) > 1016)
            battery = clock
        }
        function test_two_at_once_get_two_places() {
            board.slow = true; board.waiting = []
            sheet.addWidget("org.nizho.widget.battery", "S"); sheet.addWidget("org.nizho.widget.battery", "S")
            board.slow = false
            compare(board.waiting.map(function (w) { return w[3] + "," + w[4] }), ["192,192", "192,368"])
        }
        function test_a_full_desktop_says_so() {
            board.put("org.kde.plasma.folder", "Big", "L", 0, 0)
            board.entries[2].item.width = 1440; board.entries[2].item.height = 864
            sheet.addWidget("org.nizho.widget.timer", "M")
            compare(board.entries.length, 3); verify(sheet.notice !== "")
        }
        function test_the_panel_gives_way_to_a_selected_widget() {
            var w = board.put("org.nizho.widget.media", "Media", "S", 1080, 24)
            verify(!sheet.panelLeft)
            frame(1).forceActiveFocus(); keyClick(Qt.Key_Tab)
            verify(frame(2).activeFocus); verify(sheet.panelLeft)
            verify(!Grid.overlaps(sheet.plain(frame(2).box), sheet.plain(sheet.panelBox)))
        }
        function test_tab_goes_round() {
            var seen = []
            for (var i = 0; i < 5; i++) { seen.push(sheet.selected() ? sheet.selected().entry.name : ["search", "list", "done"].filter(function (n) { return chip(n).activeFocus })[0]); keyClick(Qt.Key_Tab) }
            compare(seen, ["Clock", "Battery", "search", "list", "done"]); verify(frame(0).activeFocus)
        }
        function test_a_line_of_the_keys_never_ends_with_a_dot_data() {
            return [{ tag: "1440", w: 1440, rows: 1 }, { tag: "1280", w: 1280, rows: 2 }, { tag: "1024", w: 1024, rows: 2 }]
        }
        function test_a_line_of_the_keys_never_ends_with_a_dot(d) {
            stage.anchors.fill = undefined; stage.width = d.w; stage.height = 752
            wait(20)
            var k = chip("keys"), flow = k.children.filter(function (c) { return c.widest !== undefined })[0]
            var words = Array.from(flow.children).filter(function (c) { return c.objectName === "keyWord" })
            var rows = 1
            compare(words.length, 6)
            words.forEach(function (w, i) {
                var last = i === 5 || words[i + 1].y !== w.y
                compare(findChild(w, "dot").visible, !last, w.modelData)
                verify(w.x + w.wide <= k.width - 32, "the words are inside")
                if (i < 5 && last)
                    rows++
            })
            compare(rows, d.rows); compare(k.height, rows * 16 + 20)
            stage.anchors.fill = screen
        }
        function test_done_ends_and_nothing_overlaps_data() {
            return [{ w: 1440, h: 864 }, { w: 1920, h: 1044 }, { w: 1536, h: 816 }, { w: 1366, h: 732 }, { w: 1280, h: 684 }]
        }
        function test_done_ends_and_nothing_overlaps(d) {
            stage.anchors.fill = undefined; stage.width = d.w; stage.height = d.h
            Catalog.widgets.forEach(function (w, i) {
                w.sizes.forEach(function (s) {
                    chip("panel").pick(i, s)
                    var p = chip("panel"), k = chip("keys")
                    verify(p.y + p.height <= d.h - 88 + (s === "L" ? 88 : 0), w.name + s + " " + (p.y + p.height))
                    verify(p.y + p.height <= d.h)
                    verify(k.x + k.width <= p.x, "keys end before the panel")
                    verify(k.y + k.height <= d.h - 88)
                    if (d.h >= 816 && s !== "L") compare(chip("list").height, p.rowPitch * 10, "all ten rows are in view")
                    var v = chip("preview"); verify(v.x + v.width <= p.width - 20)
                })
            })
            mouseClick(chip("done")); compare(ended, 1)
            stage.anchors.fill = screen
        }
    }
}
