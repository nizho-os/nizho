import QtQuick
import QtTest
import "../../convert/wheel" as FormatWheel
import "../../convert/wheel/shades.js" as Shades

TestCase {
    name: "FormatWheel"
    when: windowShown
    width: 800
    height: 600

    QtObject {
        id: backend
        signal opened(var urls, bool editMode)
        property int calls: 0
        property string operation: ""
        property string chosen: ""
        property var chosenUrls: []
        property bool darkLook: true
        property color accentNow: "#4DB491"
        function dark() { return darkLook }
        function accent() { return accentNow }
        function sizeText(urls) { return urls.length ? "1.2 MiB" : "" }
        function totalBytes(urls) { return String(urls[0]).indexOf("big") >= 0 ? 30000000 : 1200000 }
        function clearBlur() {}
        function setBlur(cx, cy, outer, inner) {}
        function formatsFor(urls) {
            if (!urls.length) return []
            if (urls.length > 1 && String(urls[0]).endsWith(".txt")) return ["zip-all", "zip"]
            if (String(urls[0]).endsWith(".jpg")) return ["webp", "smaller-image", "zip"]
            if (/\.(heic|xyz)$/i.test(String(urls[0]))) return []
            if (String(urls[0]).endsWith(".mp3")) return ["wav", "zip"]
            if (String(urls[0]).endsWith(".aac")) return ["mp3", "wav", "flac", "ogg", "m4a", "opus", "zip"]
            return ["webp", "pdf"]
        }
        function toolsFor(urls) {
            if (!urls.length) return []
            if (String(urls[0]).endsWith(".mp4")) return ["trim", "smaller", "bleep"]
            return ["crop", "redact"]
        }
        function convert(format, urls) { calls++; operation = "convert"; chosen = format; chosenUrls = urls }
        function runTool(tool, urls) { calls++; operation = "edit"; chosen = tool; chosenUrls = urls }
    }

    FormatWheel.Wheel {
        id: picker
        // The production backend is a context property; use a fake in this instance.
        property var wheel: backend
        width: 800
        height: 600
    }

    function init() {
        backend.calls = 0
        backend.operation = ""
        backend.chosen = ""
        backend.chosenUrls = []
        picker.open(["file:///tmp/example.png"], false)
    }
    function cleanup() { picker.visible = false }

    function drop(urls, raw) {
        return {
            x: picker.cx, y: picker.cy - (picker.innerR + picker.outerR) / 2,
            urls: urls, accepted: false,
            getDataAsString: function (mime) { return raw || "" },
            accept: function (action) { this.accepted = true }
        }
    }

    function test_the_accent_is_followed_and_can_be_seen_data() {
        const rows = []
        for (const look of ["dark", "light"])
            for (const c of ["#4db491", "#05a7a7", "#5497d9", "#8489da", "#ae7bc5", "#cb7196", "#d2736c", "#ca7d44",   // accents.list
                             "#f05a24", "#ffeb00", "#0a145a", "#ffffff", "#000000", "#777777"])   // the Dot style's, and the ends
                rows.push({ tag: look + " " + c, look: look, colour: c })
        return rows
    }
    function test_the_accent_is_followed_and_can_be_seen(row) {
        backend.darkLook = row.look === "dark"
        backend.accentNow = row.colour
        picker.open(["file:///tmp/example.png"], false)       // read each time the ring opens
        compare(String(picker.accent), row.colour)
        // The words of the slot you are on, and its ring against the slot, its neighbours and the ring's own face.
        verify(Shades.contrast(picker.ink, picker.slotOnFill) >= 4.5, "words")
        verify(Shades.contrast(picker.slotOnFill, picker.slotFill) > 1.05, "the slot looks like its neighbours")
        const faces = [picker.slotOnFill, picker.slotFill, picker.surface]
        for (const f of faces) verify(Shades.contrast(picker.accentEdge, f) >= 3, "ring " + picker.accentEdge + " on " + f)
        if (row.colour === "#4db491") {                       // Nizho's green stays as it was drawn
            compare(String(picker.slotOnFill), row.look === "dark" ? "#2a5a4c" : "#bfe0d1")
            compare(String(picker.accentEdge), row.look === "dark" ? "#4db491" : "#1f7a5c")
        } else {
            verify(String(picker.accentEdge) !== "#4db491" && String(picker.accentEdge) !== "#1f7a5c")
        }
        backend.darkLook = true
        backend.accentNow = "#4db491"
    }
    function test_double_pick_launches_once() {
        picker.pick(0, picker.files)
        picker.pick(0, picker.files)
        compare(backend.calls, 1)
    }
    function test_raw_uri_list_is_used_for_the_actual_conversion() {
        const event = drop([], "# comment\r\nfile:///tmp/example.png\r\n")
        picker.handleDrop(event)
        compare(backend.calls, 1)
        compare(backend.chosenUrls[0], "file:///tmp/example.png")
        verify(event.accepted)
    }
    function test_late_uri_delivery_waits_for_a_choice() {
        picker.open([], false)
        picker.handleDrop(drop([], "file:///tmp/late.png\n"))
        compare(backend.calls, 0)
        compare(picker.clickMode, true)
        compare(picker.files[0], "file:///tmp/late.png")
        picker.pick(0, picker.files)
        compare(backend.calls, 1)
    }
    function test_changed_drop_refreshes_incompatible_formats() {
        picker.handleDrop(drop(["file:///tmp/music.mp3"], ""))
        compare(backend.calls, 0)
        compare(picker.formats[0], "wav")
        picker.pick(0, picker.files)
        compare(backend.chosen, "wav")
        compare(backend.chosenUrls[0], "file:///tmp/music.mp3")
    }
    function test_invalid_selection_and_empty_drop_do_not_launch() {
        picker.pick(-1, picker.files)
        picker.pick(99, picker.files)
        picker.pick(0, [])
        const event = drop([], "")
        picker.handleDrop(event)
        compare(backend.calls, 0)
        verify(!event.accepted)
    }
    function test_off_wheel_drop_cancels_instead_of_converting() {
        const event = drop(["file:///tmp/example.png"], "")
        event.y = picker.cy - picker.outerR - 20
        compare(picker.indexAt(event.x, event.y), -1)
        picker.handleDrop(event)
        compare(backend.calls, 0)
        verify(!event.accepted)
    }
    function test_edit_drop_uses_the_same_uri_fallback() {
        picker.open(["file:///tmp/example.png"], true)
        picker.handleDrop(drop([], "file:///tmp/example.png\n"))
        compare(backend.calls, 1)
        compare(backend.operation, "edit")
        compare(backend.chosen, "crop")
    }
    function test_more_does_not_launch_until_a_format_is_chosen() {
        picker.open(["file:///tmp/music.aac"], false)
        compare(picker.formats[5], "more")
        picker.pick(5, picker.files)
        compare(backend.calls, 0)
        compare(picker.formats[0], "opus")
        picker.pick(0, picker.files)
        compare(backend.calls, 1)
        compare(backend.chosen, "opus")
    }
    function test_finished_drag_does_not_close_more_choices() {
        picker.open(["file:///tmp/music.aac"], false)
        picker.pick(5, picker.files)
        picker.handleDragExit()
        wait(450)
        verify(picker.visible)
        verify(!picker.closing)
        compare(backend.calls, 0)
    }
    function test_literal_percent_in_filename_does_not_break_label() {
        picker.files = ["file:///tmp/100%.png"]
        compare(picker.fileLabel(), "100%.png")
        picker.files = ["file:///tmp/my%20file.png"]
        compare(picker.fileLabel(), "my file.png")
    }

    function test_zip_together_comes_first_for_several_files_and_zip_each_is_named_plainly() {
        const two = ["file:///tmp/a.txt", "file:///tmp/b.txt"]
        picker.open(two, false)
        compare(picker.formats[0], "zip-all")
        compare(picker.label("zip-all"), "Zip together")
        compare(picker.label("zip"), "ZIP each")
        // one file keeps the plain name
        picker.open(["file:///tmp/example.png"], false)
        compare(picker.label("zip"), "ZIP")
    }

    function test_picking_zip_together_sends_every_file_in_one_request() {
        const two = ["file:///tmp/a.txt", "file:///tmp/b.txt"]
        picker.open(two, false)
        picker.pick(0, picker.files)
        compare(backend.calls, 1)
        compare(backend.operation, "convert")
        compare(backend.chosen, "zip-all")
        compare(backend.chosenUrls.length, 2)
    }

    function test_arrow_tab_home_and_end_move_round_the_ring() {
        // example.png offers two slots in this test's backend
        compare(picker.formats.length, 2)
        compare(picker.hover, -1)
        picker.stepBy(1); compare(picker.hover, 0)
        picker.stepBy(1); compare(picker.hover, 1)
        picker.stepBy(1); compare(picker.hover, 0)      // wraps round
        picker.stepBy(-1); compare(picker.hover, 1)     // and back
        picker.jumpTo(false); compare(picker.hover, 0)
        picker.jumpTo(true); compare(picker.hover, 1)
    }

    function test_the_first_backward_step_starts_on_the_last_slot() {
        picker.stepBy(-1)
        compare(picker.hover, picker.formats.length - 1)
    }

    function test_keyboard_pick_launches_the_slot_you_are_on_once() {
        picker.stepBy(1)
        picker.pick(picker.hover, picker.files)
        compare(backend.calls, 1)
        compare(backend.chosen, "webp")
    }

    function test_make_smaller_asks_how_much_in_a_second_ring() {
        picker.open(["file:///tmp/photo.jpg"], false)
        compare(picker.formats[1], "smaller-image")
        picker.pick(1, picker.files)
        compare(backend.calls, 0)                       // nothing runs yet
        compare(picker.levelMode, true)
        compare(picker.formats.length, 3)
        compare(picker.label(picker.formats[0]), "Light")
        compare(picker.label(picker.formats[2]), "Strong")
        picker.pick(1, picker.files)
        compare(backend.calls, 1)
        compare(backend.operation, "convert")
        compare(backend.chosen, "smaller:medium")
        compare(backend.chosenUrls[0], "file:///tmp/photo.jpg")
    }

    function test_opening_the_wheel_again_leaves_the_level_ring() {
        picker.open(["file:///tmp/photo.jpg"], false)
        picker.pick(1, picker.files)
        compare(picker.levelMode, true)
        picker.open(["file:///tmp/photo.jpg"], false)
        compare(picker.levelMode, false)
        compare(picker.formats[1], "smaller-image")
    }

    function test_empty_ring_hint_explains_heic_and_stays_plain_otherwise() {
        picker.open(["file:///tmp/IMG_0001.HEIC"], false)
        compare(picker.formats.length, 0)
        verify(picker.emptyHint().indexOf("HEIC") >= 0)
        picker.open(["file:///tmp/notes.xyz"], false)
        compare(picker.emptyHint(), "This file can't be converted yet")
        picker.open(["file:///tmp/IMG_0001.heic"], true)
        compare(picker.emptyHint(), "Edits work on pictures, PDFs, sound, video and text files")
    }

    // "Smaller" on the edit wheel asks how much first, then converts (it is not an edit window).
    function findIn(item, name) {
        for (const c of item.children) {
            if (c.objectName === name) return c
            const f = findIn(c, name)
            if (f) return f
        }
        return null
    }
    // It lay across the file names in Files without anything behind it.
    function test_the_other_way_can_be_read_over_any_window() {
        for (const edit of [false, true]) {
            picker.open([], edit)
            picker.placed = false
            picker.place(400, 300)
            const line = findIn(picker.contentItem, "otherWay")
            verify(line && line.visible)
            compare(line.color, picker.surface)
            const words = line.children[0]
            verify(words.x >= 8 && words.y >= 4 && words.x + words.width <= line.width - 8 && words.y + words.height <= line.height - 4)
        }
        picker.open(["file:///tmp/example.png"], false)
        verify(!findIn(picker.contentItem, "otherWay").visible)
    }
    function test_edit_smaller_asks_the_level_then_converts() {
        picker.open(["file:///tmp/clip.mp4"], true)
        picker.pick(1, picker.files)
        compare(backend.calls, 0)
        compare(picker.levelMode, true)
        compare(picker.formats[0], "smaller:light")
        picker.pick(2, picker.files)
        compare(backend.calls, 1)
        compare(backend.operation, "convert")
        compare(backend.chosen, "smaller:strong")
    }
    function test_other_edit_tools_still_run_as_edits() {
        picker.open(["file:///tmp/clip.mp4"], true)
        picker.pick(2, picker.files)
        compare(backend.operation, "edit")
        compare(backend.chosen, "bleep")
    }
    function test_size_is_shown_for_the_files() {
        picker.open(["file:///tmp/clip.mp4"], true)
        compare(picker.sizeLabel, "1.2 MiB")
    }

    function test_size_targets_are_offered_only_when_the_file_is_bigger() {
        picker.open(["file:///tmp/clip.mp4"], true)
        picker.pick(1, picker.files)
        compare(picker.formats.length, 3)
        picker.open(["file:///tmp/big-clip.mp4"], true)
        picker.pick(1, picker.files)
        compare(picker.formats.indexOf("smaller:10mb") >= 0, true)
        compare(picker.label("smaller:25mb"), "Under 25 MB")
    }

    function test_the_middle_says_what_a_format_slot_does() {
        picker.open(["file:///tmp/clip.mp4"], false)        // the format wheel, not the edit wheel
        const i = picker.formats.findIndex(f => picker.targets.indexOf(f) >= 0)
        verify(i >= 0, "no format slot in " + picker.formats)
        picker.hover = i
        compare(picker.hubText(), "Make a " + picker.label(picker.formats[i]) + " copy")
        const more = picker.formats.indexOf("more")
        if (more >= 0) {
            picker.hover = more
            compare(picker.hubText(), "More choices")
        }
        picker.hover = -1
        compare(picker.hubText(), "Pick one")
    }

    // The middle is a small octagon. Every line shown there has to stay inside it, cut corners included.
    // The test screen is 800 px high, so this is the ring at its smallest, as on a 768 or 720 px screen.
    function hubLines() {
        const column = findChild(picker.contentItem, "hubColumn")
        const lines = []
        for (let i = 0; i < column.children.length; i++)
            if (column.children[i].visible) lines.push(column.children[i])
        return lines
    }
    function outsideTheMiddle() {
        const a = picker.innerR * Math.cos(Math.PI / 8), diagonal = a * (1 + Math.tan(Math.PI / 8))
        const ring = findChild(picker.contentItem, "hubColumn").parent
        const out = []
        for (const line of hubLines()) {
            const at = line.mapToItem(ring, line.width / 2, 0)
            const x = Math.abs(at.x - picker.outerR) + line.paintedWidth / 2
            const y = Math.max(Math.abs(at.y - picker.outerR), Math.abs(at.y + line.height - picker.outerR))
            if (x > a || y > a || x + y > diagonal)
                out.push('"' + line.text + '" reaches ' + Math.round(x + y) + " of " + Math.round(diagonal))
        }
        return out.join(", ")
    }
    function test_the_middle_text_stays_inside_the_middle_data() {
        const rows = []
        for (const f of ["pdf", "png", "jpg", "webp", "avif", "tiff", "bmp", "mp3", "wav", "flac", "ogg", "m4a", "mp4", "mkv",
                         "docx", "webm", "opus", "text", "zip", "zip-all", "smaller-pdf", "more"])
            rows.push({ tag: "format " + f, edit: false, slot: f })
        for (const f of ["crop", "annotate", "redact", "hide-private", "background", "smaller", "clean", "rotate-left",
                         "rotate-right", "open-editor", "extract", "pdf-combine", "searchable", "resize", "copy-path", "trim",
                         "split-media", "bleep", "join", "merge", "split"])
            rows.push({ tag: "edit " + f, edit: true, slot: f })
        return rows
    }
    function test_the_middle_text_stays_inside_the_middle(row) {
        picker.open(["file:///tmp/Quarterly budget figures 2026.odp"], row.edit)
        picker.formats = [row.slot]
        picker.place(picker.width / 2, picker.height / 2)
        wait(50)
        mouseMove(picker.contentItem, picker.cx, picker.cy - (picker.innerR + picker.outerR) / 2)
        wait(20)
        verify(hubLines()[0].text !== "Pick one", "not on the slot")
        compare(outsideTheMiddle(), "")
        verify(!hubLines()[0].truncated, "words cut off: " + hubLines()[0].text)
        verify(hubLines()[0].lineCount > 2 || hubLines().length >= 2, "two lines leave room for the file name")
        mouseMove(picker.contentItem, picker.cx, picker.cy)     // back to the middle: nothing is picked there
        wait(20)
        compare(outsideTheMiddle(), "")
        compare(hubLines().length, 3)        // nothing hovered: what to do, the file and its size
    }

    function test_the_ring_keeps_clear_of_the_dock_at_the_bottom() {
        picker.open(["file:///tmp/photo.jpg"], false)
        picker.placed = false
        picker.place(picker.width / 2, picker.height - 2)       // a file right above the dock
        verify(picker.cy + picker.outerR <= picker.height - picker.dockClear,
               "ring bottom " + (picker.cy + picker.outerR) + " reaches the dock band below " + (picker.height - picker.dockClear))
        picker.placed = false
        picker.place(picker.width / 2, 2)                        // the top edge keeps its small margin
        compare(picker.cy, picker.outerR + 8)
    }

    // Motion: the ring opens from a small step and a reopen in mid-close never jumps back to the start.
    function test_opens_with_a_spring_not_a_jump() {
        compare(picker.shown, 0)
        tryVerify(function() { return picker.shown > 0.05 }, 2000)
        tryVerify(function() { return picker.shown === 1 }, 2000)
    }
    function test_reopen_in_mid_close_carries_on() {
        tryVerify(function() { return picker.shown === 1 }, 2000)
        picker.close()
        tryVerify(function() { return picker.shown < 0.7 && picker.shown > 0.05 }, 1000)
        const before = picker.shown
        picker.open(["file:///tmp/example.png"], false)
        verify(picker.visible)
        verify(Math.abs(picker.shown - before) < 0.001, "jumped from " + before + " to " + picker.shown)
        tryVerify(function() { return picker.shown === 1 }, 2000)
    }
    function test_close_hides_when_settled() {
        tryVerify(function() { return picker.shown === 1 }, 2000)
        picker.close()
        tryVerify(function() { return !picker.visible }, 2000)
        compare(picker.closing, false)
    }
}
