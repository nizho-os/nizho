import QtQuick
import QtQuick.Shapes

// The battery's level over the last hours, from UPower's own record: ink while it was used, the accent while it
// charged. UPower writes only when the level changes, so two readings can lie far apart: over half an hour the line
// between them is dashed. Nothing says why.
Item {
    id: day
    property var shell
    readonly property var look: shell.look
    property var record: []       // [{t, level, charging}], oldest first
    property int level: 0         // now
    property bool charging: false
    property double now: Date.now()
    function s(v) { return Math.round(v * shell.dpr) / shell.dpr }

    readonly property real start: s(24)
    readonly property real end: s(width - 36)
    readonly property real base: s(244)
    readonly property real rise: 1.28     // px for one percent
    readonly property double hour: 3600000
    readonly property bool there: record.length > 0
    // as long as the record goes back, one hour at least, eight at most
    readonly property double from: now - Math.max(hour, Math.min(8 * hour, there ? now - record[0].t : 0))
    function px(t) { return start + (end - start) * Math.max(0, Math.min(1, (t - from) / (now - from))) }
    function py(v) { return base - v * rise }

    // [{points, charging, hole}]: neighbours of one kind in one piece
    readonly property var pieces: {
        var all = record.filter(function (r) { return r.t > from - 600000 && r.t < now })   // one point before the start, so the line begins at the edge
        all.push({ t: now, level: level, charging: charging })
        var out = []
        for (var i = 1; i < all.length; i++) {
            var a = all[i - 1], b = all[i], hole = b.t - a.t > 30 * 60000, last = out[out.length - 1]
            if (!last || last.hole !== hole || last.charging !== b.charging) out.push(last = { points: [Qt.point(px(a.t), py(a.level))], charging: b.charging, hole: hole })
            last.points.push(Qt.point(px(b.t), py(b.level)))
        }
        return out
    }
    // a record that has only just begun says since when
    readonly property bool early: there && now - record[0].t < 2 * hour
    readonly property var marks: {
        var span = now - from, step = span > 5 * hour ? 2 * hour : span > 2 * hour ? hour : hour / 2, d = new Date(from), out = []
        d.setHours(Math.floor(d.getHours() / 2) * 2, 0, 0, 0)
        for (var t = d.getTime(); t < now; t += step)
            if (t >= from && px(t) < end - 52 && (!early || px(t) > px(record[0].t) + 110)) out.push(t)
        return out
    }

    component Words: Text { textFormat: Text.PlainText; color: day.look.ink2; font.pixelSize: 12; font.features: { "tnum": 1 }; Accessible.ignored: true }

    Repeater {
        model: day.there ? day.pieces : []
        Shape {
            id: piece
            required property var modelData
            preferredRendererType: Shape.CurveRenderer
            ShapePath {
                strokeWidth: -1
                fillColor: piece.modelData.hole ? day.look.blend(0.04) : piece.modelData.charging ? day.look.mix(day.look.accent, 0.2) : day.look.blend(0.1)
                PathPolyline { path: [Qt.point(piece.modelData.points[0].x, day.base)].concat(piece.modelData.points, [Qt.point(piece.modelData.points[piece.modelData.points.length - 1].x, day.base)]) }
            }
        }
    }
    // hair, as ink over whatever lies under it: the line in the middle also crosses the filled hours
    Repeater {
        model: [0, 50, 100]
        Rect { shell: day.shell; required property int modelData; y: day.s(day.py(modelData)); width: day.width; height: 1 / day.shell.dpr; color: Qt.alpha(day.look.ink, day.look.hairInk) }
    }
    Repeater {
        model: day.there ? day.pieces : []
        Shape {
            id: line
            required property var modelData
            preferredRendererType: Shape.CurveRenderer
            ShapePath {
                strokeWidth: line.modelData.hole ? 1.5 : 2
                strokeStyle: line.modelData.hole ? ShapePath.DashLine : ShapePath.SolidLine
                dashPattern: [2, 2]
                strokeColor: line.modelData.hole ? day.look.ink2 : line.modelData.charging ? day.look.accent : day.look.ink
                fillColor: "transparent"
                joinStyle: ShapePath.RoundJoin
                capStyle: line.modelData.hole ? ShapePath.FlatCap : ShapePath.RoundCap
                PathPolyline { path: line.modelData.points }
            }
        }
    }
    Repeater {
        model: [50, 100]
        Words { required property int modelData; x: day.s(day.width - 4 - width); y: day.s(day.py(modelData) - 4 - height); text: modelData + " %" }
    }
    Rect {
        shell: day.shell
        visible: day.there
        x: day.s(day.end - 5); y: day.s(day.py(day.level) - 5); width: day.s(10); height: day.s(10); radius: width / 2
        color: day.charging ? day.look.accent : day.look.ink
    }
    Repeater {
        model: day.there ? day.marks : []
        Words { required property double modelData; x: day.s(day.px(modelData) - width / 2); y: day.s(254); text: new Date(modelData).toLocaleTimeString(Qt.locale(), Locale.ShortFormat) }
    }
    Words { visible: day.there; x: day.s(day.end - width / 2); y: day.s(254); text: "Now"; color: day.look.ink }
    Words { visible: day.early && day.px(day.record[0].t) < day.end - 100; x: day.s(day.px(visible ? day.record[0].t : day.from)); y: day.s(254); text: day.early ? "Since " + new Date(day.record[0].t).toLocaleTimeString(Qt.locale(), Locale.ShortFormat) : "" }
    Words { visible: !day.there; x: day.start; y: day.s(day.py(25) - height / 2); text: "No battery record yet" }
}
