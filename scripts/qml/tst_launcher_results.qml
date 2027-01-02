import QtQuick
import QtQuick.Layouts
import QtTest
import org.kde.kitemmodels as KItemModels
import "../../desktop/plasma-launcher/contents/ui" as Launcher

// The list of results while words are typed, deleted and typed again. The search underneath behaves as Plasma's does: its
// rows change in place, change their order, come and go in many steps for one answer, also after the next letter.
// On 30 December 2026 rows of older words stayed on the screen, drawn over the new ones, while the count was right. So
// this looks at what is drawn: one row at each place, and the same picture as a list made afresh.
TestCase {
    id: test
    name: "LauncherResults"
    when: windowShown
    visible: true
    width: 320
    height: 560

    property int seed: 1
    property bool withKeys: false
    function chance(n) { seed = (seed * 48271) % 2147483647; return seed % n }

    readonly property var words: ["Sound", "System", "Settings", "Screen", "Scanner", "Text", "Terminal", "Software", "Solitaire", "Kate", "Mixer", "Editor"]

    ListModel { id: raw }
    // As in Plasma, the rows are put in order by how well they fit, which changes with every letter.
    KItemModels.KSortFilterProxyModel { id: search; sourceModel: raw; sortRoleName: "fit"; sortOrder: Qt.DescendingOrder }

    Launcher.SearchList {
        id: results
        source: search
        chosen: test.withKeys ? view.currentIndex : -1
        onMoved: to => view.currentIndex = to
    }

    component Row: Rectangle {
        property string words
        width: 320
        height: 30
        color: "transparent"
        Text { x: 8; y: 6; text: parent.words; font.pixelSize: 14 }
    }
    Rectangle {
        id: sheet
        width: 320
        height: 560
        color: "#ffffff"
        // As in the launcher: a layout gives the list the height of its rows, so its height changes while the rows do.
        ColumnLayout {
            width: 320
            height: Math.min(560, implicitHeight)
            ListView {
                id: view
                Layout.fillWidth: true
                Layout.fillHeight: true
                Layout.preferredHeight: count > 0 ? 44 + (count - 1) * 32 : 90
                spacing: 2
                clip: true
                model: results.lines
                header: Item { height: 14 }
                delegate: Launcher.ResultSlot {
                    id: slot
                    objectName: "row"
                    width: 320
                    rowHeight: 30
                    leadHeight: 44
                    Row { height: parent.height; words: results.entries[slot.index]?.display ?? "" }
                }
            }
        }
    }
    Rectangle {
        id: fresh
        visible: false
        width: 320
        height: 560
        color: "#ffffff"
        Column {
            spacing: 2
            Repeater { id: afresh; delegate: Row { required property string modelData; required property int index; height: index === 0 ? 44 : 30; words: modelData } }
        }
    }

    function row() {
        return { fit: chance(90), display: words[chance(12)] + " " + words[chance(12)] + " " + chance(100), description: "", favoriteId: "", url: "", decoration: "" }
    }
    // One answer of the search: every row changes, one after the other, and then there are more or fewer of them.
    function answer(count) {
        for (let i = 0; i < count; i++) {
            if (i < raw.count) raw.set(i, row())
            else raw.append(row())
        }
        while (raw.count > count) raw.remove(raw.count - 1)
    }
    function drawn() {
        const rows = []
        for (const item of view.contentItem.children)
            if (item.objectName === "row" && item.visible && item.y + 14 < view.height) rows.push(item)
        return rows.sort((a, b) => a.y - b.y)
    }
    function look(when) {
        // A frame, and the read that is asked for after the last change of a turn.
        wait(30)
        const rows = drawn(), names = results.entries.map(e => e.display)
        compare(rows.map(r => r.y).join(), names.map((n, i) => i * 32).slice(0, rows.length).join(), "one row at each place " + when)
        compare(rows.map(r => r.row[0].words).join(), names.slice(0, rows.length).join(), "the rows say what was found " + when)
        verify(rows.length === names.length || rows.length * 32 >= view.height, "no result is missing " + when)
    }
    function samePicture(when) {
        view.positionViewAtBeginning()
        afresh.model = results.entries.map(e => e.display)
        fresh.visible = true
        waitForRendering(fresh)
        const wanted = grabImage(fresh)
        fresh.visible = false
        waitForRendering(sheet)
        verify(wanted.equals(grabImage(sheet)), "the same picture as a list made afresh " + when)
    }

    function init() { raw.clear(); results.typed = ""; withKeys = false }

    function test_only_the_results_of_the_words_are_drawn_data() {
        return [
            { tag: "slowly", words: ["s", "so", "sou", "soun", "sound"], wait: true },
            { tag: "fast", words: ["s", "so", "sou", "soun", "sound", "sounds"], wait: false },
            { tag: "deleting", words: ["sound", "soun", "sou", "so", "s", "", "s", "se", "set"], wait: true },
            { tag: "two words", words: ["system", "system ", "system s", "system sou", "text editor"], wait: true },
            { tag: "a key held", words: Array.from({ length: 24 }, (x, i) => "s".repeat(i % 12 + 1)), wait: false },
            { tag: "nothing found", words: ["s", "sx", "sxq", "sx", "s"], wait: true },
            { tag: "closed and opened", words: ["sou", "", "sou", "", "te", "", "sys"], wait: true },
        ]
    }
    function test_only_the_results_of_the_words_are_drawn(d) {
        for (let round = 1; round <= 4; round++) {
            seed = round * 7919
            init()
            for (const word of d.words) {
                results.typed = word
                if (d.wait && chance(2) === 0) wait(20)
                answer(word === "" ? 0 : chance(80))
                // The rest of an answer comes a moment later.
                if (word !== "" && chance(3) === 0) {
                    wait(16)
                    answer(chance(80))
                }
                if (d.wait) look("after \"" + word + "\", round " + round)
            }
            look("at the end of round " + round)
            samePicture("in round " + round)
        }
    }

    function theirs() { return results.entries.filter(e => !e.page).map(e => e.display) }
    // Until the new answer is there, Enter must not open what was found for the old words.
    function test_old_results_are_gone_with_the_letter() {
        for (const app of ["Sound Editor", "Software"]) raw.append({ fit: 1, display: app, description: "", favoriteId: app, url: "", decoration: "" })
        results.typed = "so"
        compare(theirs().sort(), ["Software", "Sound Editor"])
        results.typed = "sof"
        compare(theirs(), ["Software"])
    }

    // The arrow keys stand on a result, not on a place: it stays marked when others come in above it.
    function test_the_marked_result_stays_marked() {
        raw.append({ fit: 5, display: "Terminal", description: "", favoriteId: "t", url: "", decoration: "" })
        results.typed = "te"
        look("one result")
        view.currentIndex = 0
        withKeys = true
        raw.append({ fit: 50, display: "Text Editor", description: "", favoriteId: "e", url: "", decoration: "" })
        look("two results")
        compare(results.entries[view.currentIndex].display, "Terminal")
    }

    // One letter must not make Enter open a tool that almost nobody needs.
    function test_a_technical_program_comes_after_the_others_data() { return [{ tag: "found first", fit: 5 }, { tag: "found last", fit: 90 }] }
    function test_a_technical_program_comes_after_the_others(d) {
        raw.append({ fit: d.fit, display: "Sieve Editor", description: "", favoriteId: "applications:org.kde.sieveeditor.desktop", url: "", decoration: "" })
        raw.append({ fit: 50, display: "Screenshot", description: "", favoriteId: "applications:org.kde.spectacle.desktop", url: "", decoration: "" })
        results.typed = "s"
        compare(theirs(), ["Screenshot", "Sieve Editor"])
        results.typed = "sieve editor"
        compare(results.entries[0].display, "Sieve Editor")
    }
}
