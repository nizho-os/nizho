import QtQuick
import QtTest
import org.kde.kirigami as Kirigami
import "../../desktop/plasma-brand/contents/ui" as Brand

// The mark, the space the panel leaves, and the name: a click anywhere opens the launcher.
TestCase {
    id: test
    name: "BrandButton"
    when: windowShown
    visible: true
    width: 200
    height: 40
    property int opened: 0

    // As the panel lays them out: a gap of smallSpacing between two widgets.
    Row {
        spacing: Kirigami.Units.smallSpacing
        MouseArea { id: mark; width: 28; height: 36; onClicked: test.opened++ }
        Item { id: name; width: 60; height: 36; Brand.NameButton { anchors.fill: parent; onClicked: test.opened++ } }
    }
    function test_no_place_between_the_mark_and_the_name_does_nothing() {
        for (var x = 0; x < name.x + name.width; x++) {
            opened = 0
            mouseClick(test, x, 18)
            compare(opened, 1, "a click at x = " + x)
        }
    }
}
