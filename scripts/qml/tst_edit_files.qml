// The files on the desktop beside the widgets (desktop/plasma-desktop-edit/DesktopFiles.qml), with a stand-in for
// Plasma's folder view. The real one puts a new file into the first empty cell, or after the last file
// (firstFreeRow() and sourceRowsAboutToBeInserted() in Plasma 6.8.4's positioner.cpp), and never looks at widgets.
import QtQuick
import QtTest
import "../../desktop/plasma-desktop-edit"

Item {
    id: desk
    width: 1440; height: 852

    // Seven files in a column, columns from the right, each cell 110 x 120.
    Item {
        id: folder
        property int status: 1
        property int perStripe: 7
        property int flow: GridView.FlowTopToBottom
        property int cellWidth: 110
        property int cellHeight: 120
        property var editor: null
        property Item view: Item {
            parent: folder
            width: 1440; height: 852
            property int effectiveLayoutDirection: Qt.RightToLeft
            property int count: positioner.names.length
            property var model: positioner
        }
    }
    QtObject {
        id: positioner
        property bool enabled: true
        property var names: []
        property var moves: []
        signal rowsInserted()
        signal dataChanged()
        function isBlank(i) { return !names[i] }
        function index(row, column) { return row }
        function data(i, role) { return role === Qt.DisplayRole ? names[i] : undefined }
        function move(list) {
            moves = moves.concat(list)
            var now = names.slice()
            for (var i = 0; i < list.length; i += 2) {
                while (now.length <= list[i + 1]) now.push("")
                now[list[i + 1]] = now[list[i]]; now[list[i]] = ""
            }
            names = now
            dataChanged()
        }
        function arrives(name) {
            var now = names.slice(), at = now.indexOf("")
            if (at >= 0) now[at] = name
            else now.push(name)
            names = now
            if (at >= 0) dataChanged()
            else rowsInserted()
        }
    }
    Component { id: making; DesktopFiles { view: folder; layout: desk; cards: function () { return tc.cards } } }

    TestCase {
        id: tc
        name: "EditFiles"
        when: windowShown
        property var files
        property var cards: []

        function init() {
            positioner.names = ["Photos", "notes.txt", "report.odt"]; positioner.moves = []; positioner.enabled = true
            folder.status = 1; folder.editor = null; folder.view.effectiveLayoutDirection = Qt.RightToLeft; cards = []
            files = making.createObject(desk)
            wait(700)
        }
        function cleanup() { files.destroy(); wait(0) }
        function at(r) { return [r.x, r.y, r.width, r.height].join(",") }

        function test_where_the_files_are() {
            // A little less than the cell: its outermost pixels are empty.
            compare(files.taken().map(at), ["1336,6,98,108", "1336,126,98,108", "1336,246,98,108"])
            positioner.names = ["a", "", "", "", "", "", "", "b"]
            compare(files.taken().map(at), ["1336,6,98,108", "1226,6,98,108"])
            folder.view.effectiveLayoutDirection = Qt.LeftToRight
            compare(files.taken().map(at), ["6,6,98,108", "116,6,98,108"])
        }
        function test_a_desktop_without_files_on_it() {
            files.view = null
            compare(files.taken().length, 0)
            verify(files.ready)
        }
        function test_a_new_file_does_not_stay_under_a_widget() {
            cards = [{ x: 1264, y: 340, width: 160, height: 160 }]   // over the fourth and the fifth cell
            positioner.arrives("new.txt")
            compare(positioner.names[3], "new.txt")
            tryVerify(function () { return positioner.names[5] === "new.txt" }, 3000)
            compare(positioner.names.slice(0, 3), ["Photos", "notes.txt", "report.odt"])
            // The next one too, and it takes the next free cell.
            positioner.arrives("more.txt")
            tryVerify(function () { return positioner.names[6] === "more.txt" }, 3000)
            compare(positioner.moves, [3, 5, 3, 6])
        }
        function test_several_at_once_and_a_whole_column() {
            cards = [{ x: 1088, y: 340, width: 336, height: 336 }]
            positioner.arrives("1"); positioner.arrives("2"); positioner.arrives("3")
            tryVerify(function () { return positioner.names[6] === "1" }, 3000)
            compare(positioner.names.indexOf("2"), 7, "the next column")
            compare(positioner.names.indexOf("3"), 8)
        }
        function test_files_that_were_there_stay() {
            // Somebody has put a widget there with Plasma's own means, or before this.
            cards = [{ x: 1264, y: 100, width: 160, height: 160 }]
            positioner.arrives("new.txt")
            wait(700)
            compare(positioner.moves, [])
            compare(positioner.names, ["Photos", "notes.txt", "report.odt", "new.txt"])
        }
        function test_not_while_a_name_is_typed() {
            cards = [{ x: 1264, y: 340, width: 160, height: 160 }]
            folder.editor = { targetItem: desk }
            positioner.arrives("New File.txt")
            wait(1200)
            compare(positioner.moves, [])
            folder.editor = { targetItem: null }
            tryVerify(function () { return positioner.names[5] === "New File.txt" }, 3000)
        }
        function test_sorted_files_keep_their_order() {
            // Plasma places sorted files itself; it takes no wishes then.
            positioner.enabled = false
            cards = [{ x: 1264, y: 340, width: 160, height: 160 }]
            positioner.arrives("new.txt")
            wait(700)
            compare(positioner.moves, [])
        }
        function test_no_free_cell_in_sight() {
            cards = [{ x: 0, y: 340, width: 1440, height: 512 }]
            var all = []
            for (var i = 0; i < 91; i++) all.push(i % 7 < 3 ? "f" + i : "")
            positioner.names = all; positioner.dataChanged(); wait(700)
            positioner.arrives("new.txt")
            wait(700)
            compare(positioner.moves, [], "it stays where Plasma has put it")
        }
    }
}
