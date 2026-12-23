import QtQuick
import QtTest
import "../../desktop/plasma-quicksettings/contents/ui" as M
import "../../desktop/plasma-quicksettings/contents/ui/parts" as P
import "../../desktop/plasma-quicksettings/contents/ui/backend" as B

// Every page's header is in place from the moment the page is opened: Back at the left, the name after it,
// and whatever the page adds (a switch, a button) at the right, never on top of one another. Checked right
// after opening, while the page slides and when it has arrived, with animations on and off.
TestCase {
    id: test
    name: "MenuHeaders"
    when: windowShown
    width: 460
    height: 900
    visible: true

    function i18n(text) {
        for (var i = 1; i < arguments.length; i++) text = text.replace("%" + i, arguments[i])
        return text
    }

    P.Theme { id: light }
    Component { id: netC; B.Network {} }
    Component { id: btC; B.Bluetooth {} }
    Component { id: batteryC; B.Battery {} }
    Component { id: notesC; B.Notes {} }
    Component { id: clipsC; B.Clipboard {} }
    Component { id: menuC; M.Menu { t: light; maxHeight: 700 } }

    function header(page) {
        for (var i = 0; i < page.children.length; i++)
            if (page.children[i].backButton !== undefined) return page.children[i]
        return null
    }
    function box(item, page) { var p = item.mapToItem(page, 0, 0); return { x: p.x, y: p.y, w: item.width, h: item.height } }

    function checkHeader(menu, when) {
        var page = menu.pageItem, head = header(page), at = menu.page + " " + when
        verify(head !== null, at)
        var back = box(head.backButton, page)
        compare([back.x, back.y, back.w, back.h], [6, 8, 40, 40], at + ": Back")
        var title = null, tail = null
        compare(head.children.length, 3, at + ": the header holds Back, the name and the right-hand slot, nothing loose")
        for (var i = 0; i < head.children.length; i++) {
            var c = head.children[i]
            if (typeof c.text === "string") title = box(c, page)
            else if (c !== head.backButton) tail = c
        }
        compare(title.x, 50, at + ": the name")
        verify(title.w > 0, at)
        for (var j = 0; j < tail.children.length; j++) {
            var extra = tail.children[j]
            if (!extra.visible) continue
            var e = box(extra, page)
            verify(e.x >= title.x + title.w - 0.5, at + ": something at the right starts at " + e.x + ", over the name")
            verify(e.x > back.x + back.w, at + ": something lies on Back, at " + e.x)
            // 424; a switch has 1 px of hit area beyond it.
            compare(e.x + e.w, e.w === 40 ? 425 : 424, at + ": right edge")
        }
    }

    function test_headers_data() {
        var rows = []
        var names = ["wifi", "bluetooth", "sound", "battery", "display", "notifications", "clipboard"]
        for (var i = 0; i < names.length; i++) {
            rows.push({ tag: names[i] + ", animated", page: names[i], animate: true })
            rows.push({ tag: names[i] + ", still", page: names[i], animate: false })
        }
        return rows
    }
    function test_headers(data) {
        var menu = createTemporaryObject(menuC, test, { animate: data.animate, net: createTemporaryObject(netC, test),
            bt: createTemporaryObject(btC, test), battery: createTemporaryObject(batteryC, test),
            notes: createTemporaryObject(notesC, test), clips: createTemporaryObject(clipsC, test) })
        wait(30)
        menu.open(data.page)
        checkHeader(menu, "right after opening")
        if (data.animate) {
            wait(60)
            checkHeader(menu, "while sliding")
        }
        tryCompare(menu.pageItem.parent, "x", 0, 2000)
        wait(30)
        checkHeader(menu, "when it has arrived")
    }
}
