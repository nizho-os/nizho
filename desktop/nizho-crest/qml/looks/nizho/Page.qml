import QtQuick

// What every page of the open panel is made of. The frame loads a page when it is opened and drops it when it is
// gone or the panel is shut, so whatever a page reads or times lives and ends with it.
//   size      `width` x `height`: above the strip. Narrower than 920 on a small screen: place things from it.
//   the strip  stays free between stripFrom and stripTo (y 297, 30 high, on the line of the icons and the button): a
//             page may put something there.
//   colours   only from `look`; the accent marks the one live thing of the page.
//   places    through s(), so that they lie on whole device pixels.
//   time      a page may run a timer or an animation only while `showing`.
//   keyboard  focusFirst() puts the keyboard on the page's main control and says true, or false if it has none.
Item {
    property var shell
    readonly property var look: shell.look
    readonly property bool showing: visible && shell.wantOpen
    function s(v) { return Math.round(v * shell.dpr) / shell.dpr }
    function focusFirst() { return false }
    width: 2 * shell.geo.openHalfW
    height: shell.geo.pageDepth
    readonly property real stripFrom: look.tabFirst + look.tabStep * look.pages.length
    readonly property real stripTo: width - (shell.barButton ? look.barButtonGap + look.barButtonW(width) + 8 : 76)
}
