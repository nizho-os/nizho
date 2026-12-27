import QtQuick
import QtTest
import "../../desktop/plasma-dot-common"

// Text the dot font has no cells for (an emoji, Tamil) is drawn by an ordinary Text. It must be plain text: an app name
// or a network name can contain markup, and must not be able to hide or restyle parts of its own row.
TestCase {
    name: "DotLabelPlain"
    width: 600
    height: 200
    when: windowShown
    visible: true

    Component { id: labelC; DotLabel { } }

    function fallbackOf(label) {
        for (var i = 0; i < label.children.length; i++)
            if (label.children[i].textFormat !== undefined && label.children[i].font !== undefined)
                return label.children[i]
        return null
    }
    function test_the_fallback_text_is_plain_text() {
        var l = createTemporaryObject(labelC, this, { text: "\u2603<font color=\"#00000000\">hidden</font>" })
        verify(l); verify(!l.supported)
        var f = fallbackOf(l)
        verify(f !== null)
        compare(f.textFormat, Text.PlainText)
    }
    function test_markup_in_a_name_is_shown_as_it_is_not_interpreted() {
        var tagged = createTemporaryObject(labelC, this, { text: "\u2603<b>aaaa</b>" })
        var plain = createTemporaryObject(labelC, this, { text: "\u2603aaaa" })
        verify(tagged.implicitWidth > plain.implicitWidth * 1.4, tagged.implicitWidth + " vs " + plain.implicitWidth)
    }
}
