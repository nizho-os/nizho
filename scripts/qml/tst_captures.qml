import QtQuick
import QtTest
import "../../desktop/plasma-statuspill/contents/ui/Captures.js" as Captures

// The privacy indicator's shared text: dots tooltip and quick-settings lines.
TestCase {
    name: "Captures"

    function cap(kind, extra) {
        var c = { app_id: null, kind: kind, name: "Zoom", path: null, since: 0, source: "program" }
        for (var k in extra) c[k] = extra[k]
        return c
    }

    function test_parse_valid() {
        var l = Captures.parse('[{"source":"program","kind":"camera","name":"Zoom","path":"/usr/bin/zoom","since":100,"app_id":null}]')
        compare(l.length, 1)
        compare(l[0].kind, "camera")
        compare(l[0].path, "/usr/bin/zoom")
        compare(l[0].since, 100)
        compare(l[0].app_id, null)
    }
    function test_parse_bad_data() {
        compare(Captures.parse("not json").length, 0)
        compare(Captures.parse("").length, 0)
        compare(Captures.parse("[]").length, 0)
        compare(Captures.parse("{}").length, 0)
        compare(Captures.parse("null").length, 0)
    }
    function test_parse_drops_unknown_kind() {
        var l = Captures.parse('[{"kind":"gps","name":"x"},{"kind":"screen","name":"y"},5,null]')
        compare(l.length, 1)
        compare(l[0].kind, "screen")
    }
    function test_order() {
        var l = Captures.parse('[{"kind":"screen","name":"A"},{"kind":"microphone","name":"B"},{"kind":"camera","name":"C"},{"kind":"camera","name":"D"}]')
        compare(l.map(function (c) { return c.name }).join(), "C,D,B,A")
        compare(Captures.kindsActive(l).join(), "camera,microphone,screen")
        compare(Captures.kindsActive([cap("screen"), cap("screen")]).join(), "screen")
        compare(Captures.kindsActive([]).length, 0)
    }
    function test_colours_and_labels() {
        compare(Captures.colour("camera"), "#3fbf7f")
        compare(Captures.colour("microphone"), "#f0a63a")
        compare(Captures.colour("screen"), "#4f8fe0")
        compare(Captures.colour("camera", true), "#17714a")
        compare(Captures.colour("microphone", true), "#8f5300")
        compare(Captures.colour("screen", true), "#2c5fb3")
        compare(Captures.colour("nope", true), "")
        compare(Captures.lightBar(Qt.rgba(0.07, 0.07, 0.07, 1)), true)    // dark text: light bar
        compare(Captures.lightBar(Qt.rgba(0.95, 0.95, 0.95, 1)), false)   // light text: dark bar
        compare(Captures.lightBar(undefined), false)
        compare(Captures.label("camera"), "Camera")
        compare(Captures.label("microphone"), "Microphone")
        compare(Captures.label("screen"), "Screen sharing")
    }
    function test_tooltip() {
        compare(Captures.tooltip([cap("microphone"), cap("camera")]), "Camera: Zoom · Microphone: Zoom")
        compare(Captures.tooltip([cap("camera"), cap("camera", { name: "Cheese" }), cap("camera")]), "Camera: Zoom, Cheese")
        compare(Captures.tooltip([cap("screen", { name: "OBS" })]), "Screen sharing: OBS")
        compare(Captures.tooltip([]), "")
    }
    function test_tooltip_app_named() {
        compare(Captures.tooltip([cap("camera", { name: "Firefox", source: "app" })]), "Camera: Firefox (name given by the app)")
        compare(Captures.tooltip([cap("camera", { name: "Firefox", source: "program" })]), "Camera: Firefox")
        // same bare name, different trust: both shown, same text twice is shown once
        compare(Captures.tooltip([cap("camera", { name: "X", source: "app" }), cap("camera", { name: "X", source: "program" }), cap("camera", { name: "X", source: "app" })]),
                "Camera: X (name given by the app), X")
    }
    // Another account's program that opened the camera itself has no name, so none was given by it either.
    function test_no_name() {
        var c = cap("camera", { name: "", source: "app" })
        compare(Captures.tooltip([c]), "Camera: An app (could not be named)")
        compare(Captures.detail(c), "Camera · could not be named")
        verify(!Captures.selfNamed(c) && Captures.selfNamed(cap("camera", { name: "X", source: "app" })))
    }
    function test_detail() {
        compare(Captures.detail(cap("camera", { source: "program", path: "/usr/bin/zoom" })), "Camera · /usr/bin/zoom")
        compare(Captures.detail(cap("microphone", { source: "portal", app_id: "org.example.App" })), "Microphone · org.example.App")
        compare(Captures.detail(cap("microphone", { source: "app" })), "Microphone · name given by the app")
        compare(Captures.detail(cap("screen", { source: "program", path: null })), "Screen sharing · name given by the app")
    }
    function test_since() {
        compare(Captures.since(cap("camera")), "")
        compare(Captures.since(cap("camera", { since: 0 })), "")
        compare(Captures.since({ kind: "camera" }), "")
        var d = new Date(2026, 11, 6, 9, 5)
        compare(Captures.since(cap("camera", { since: d.getTime() / 1000 })), "since 09:05")
        compare(Captures.since(cap("camera", { since: d.getTime() / 1000 }), function (x) { return "T" + x.getHours() }), "since T9")
    }
    function test_display_name() {
        compare(Captures.displayName(cap("camera")), "Zoom")
        compare(Captures.displayName(cap("camera", { name: "", app_id: "org.a.B" })), "org.a.B")
        compare(Captures.displayName(cap("camera", { name: "", app_id: null })), "An app")
        compare(Captures.displayName(null), "An app")
    }
    function test_icons() {
        compare(Captures.icon("camera"), "camera-web-symbolic")
        compare(Captures.icon("microphone"), "audio-input-microphone-symbolic")
        compare(Captures.icon("screen"), "monitor-symbolic")
        compare(Captures.icon("other"), "")
    }
    function test_row() {
        var r = Captures.row(cap("camera", { path: "/usr/bin/zoom", since: 3600 }), function (x) { return "T" })
        compare(r.title, "Zoom")
        compare(r.detail, "Camera · /usr/bin/zoom")
        compare(r.since, "since T")
        compare(Captures.row(cap("camera", { since: 0 }), function (x) { return "T" }).since, "")
    }
    function test_no_forbidden_words() {
        var list = Captures.parse('[{"kind":"camera","name":"Zoom","source":"program","path":"/usr/bin/zoom","since":5},{"kind":"microphone","name":"M","source":"portal","app_id":"a.b"},{"kind":"screen","name":"S"}]')
        var texts = [Captures.tooltip(list)]
        for (var i = 0; i < list.length; i++) {
            texts.push(Captures.detail(list[i]), Captures.since(list[i]), Captures.label(list[i].kind))
            var r = Captures.row(list[i])
            texts.push(r.title, r.detail, r.since)
        }
        for (var j = 0; j < texts.length; j++)
            verify(!/verified|secure/i.test(texts[j]), texts[j])
    }
}
