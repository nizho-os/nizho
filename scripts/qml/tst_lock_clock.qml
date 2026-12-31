// The lock screen's clock (desktop/lockscreen/NizhoClock.qml): with only the clock on screen the time and the date
// start on one left line at the size of the approved picture, on every screen; with the password field the clock
// is where and how KDE draws it. The stand-in is built like KDE's Clock.qml: a column of two centred labels.
import QtQuick
import QtQuick.Layouts
import QtQuick.Window
import QtTest
import "../../desktop/lockscreen"

Item {
    id: stage
    width: 3840
    height: 2160

    Component {
        id: make
        Item {
            id: screen
            property alias clock: column
            property alias place: where
            property alias time: timeLabel
            property alias date: dateLabel
            ColumnLayout {
                id: column
                x: where.clockX
                y: where.clockY
                Text { id: timeLabel; text: "10:27"; font.pointSize: 72; font.weight: Font.DemiBold; font.letterSpacing: -3; font.wordSpacing: 3; Layout.alignment: Qt.AlignHCenter }
                Text { id: dateLabel; text: "Monday, 28 December 2026"; font.pointSize: 24; Layout.alignment: Qt.AlignHCenter }
            }
            NizhoClock {
                id: where
                clock: column
                area: screen
                passwordY: 40
                duration: 0
            }
        }
    }

    TestCase {
        name: "LockClock"
        when: windowShown

        function screen(width, height, time, date) {
            const s = createTemporaryObject(make, stage, { width: width, height: height });
            verify(s, "the stand-in loads");
            if (time)
                s.time.text = time;
            if (date)
                s.date.text = date;
            waitForRendering(s);
            return s;
        }
        function near(got, want, slack, what) {
            verify(Math.abs(got - want) <= slack, what + ": " + got + ", wanted " + want);
        }

        function test_the_approved_size_data() {
            return [
                { tag: "1920x1080", w: 1920, h: 1080, time: 139.3, date: 34.0 },
                { tag: "1366x768", w: 1366, h: 768, time: 99.1, date: 24.2 },
                { tag: "3840x2160", w: 3840, h: 2160, time: 278.6, date: 68.0 },
                { tag: "2560x1080, wide", w: 2560, h: 1080, time: 139.3, date: 34.0 },
                { tag: "1080x1920, upright", w: 1080, h: 1920, time: 78.4, date: 19.1 },
            ];
        }
        function test_the_approved_size(row) {
            const s = screen(row.w, row.h);
            // A point is 4/3 of a pixel in Qt at every scale of the screen.
            near(s.time.font.pointSize * 4 / 3, row.time, 0.2, "the time's size in pixels");
            near(s.date.font.pointSize * 4 / 3, row.date, 0.2, "the date's size in pixels");
            near(s.time.font.letterSpacing, -3 * row.time / 139.3, 0.01, "the letters' narrowing follows the size");
            near(s.time.font.wordSpacing, 3 * row.time / 139.3, 0.01, "and the gap before PM");
            near(s.clock.x, row.w * 0.083, 0.5, "the clock's left edge");
            // The figures' top: 27.1 % of the height (their top lies 0.242 of the size under the label's top).
            near(s.clock.y + s.place.timePixels * 0.242, row.h * 0.271, 0.5, "the figures' top");
            verify(s.clock.x + s.clock.width <= row.w, "the clock ends on the screen");
            const ratio = Screen.devicePixelRatio;
            for (const v of [s.clock.x, s.clock.y])
                near(v * ratio, Math.round(v * ratio), 0.001, "on a whole pixel of the screen");
        }

        function test_one_left_line_data() {
            return [
                { tag: "24 hours", time: "22:27", date: "Monday, 28 December 2026" },
                { tag: "12 hours", time: "10:27 PM", date: "Monday, 28 December 2026" },
                { tag: "a short date", time: "10:27 PM", date: "28.12.26" },
                { tag: "a long date, German", time: "22:27", date: "Donnerstag, 31. Dezember 2026" },
                { tag: "a long date, Tamil", time: "பிற்பகல் 10:27", date: "திங்கள், 28 டிசம்பர், 2026" },
            ];
        }
        function test_one_left_line(row) {
            for (const size of [[1366, 768], [1920, 1080]]) {
                const s = screen(size[0], size[1], row.time, row.date);
                tryCompare(s.time, "x", 0, 1000, "the time starts at the clock's left edge");
                tryCompare(s.date, "x", 0, 1000, "the date starts at the clock's left edge");
                compare(s.clock.spacing, 0, "no gap between the two lines");
                verify(s.clock.x + s.clock.width <= size[0], "it ends on the screen: " + (s.clock.x + s.clock.width));
            }
        }

        function test_the_password_state_is_kdes() {
            const s = screen(1920, 1080, "10:27 PM", "Monday, 28 December 2026");
            const gap = s.place.gap;
            s.place.idle = false;
            waitForRendering(s);
            compare(s.time.font.pointSize, 72);
            compare(s.date.font.pointSize, 24);
            compare(s.time.font.letterSpacing, -3);
            compare(s.time.font.wordSpacing, 3);
            compare(s.clock.spacing, gap);
            tryVerify(() => Math.abs(s.date.x + s.date.width / 2 - s.clock.width / 2) <= 1, 1000, "the layout settled");
            near(s.clock.x + s.clock.width / 2, 960, 0.5, "the clock's middle");
            compare(s.clock.y, 40);
            // Both lines centred again, as KDE has them.
            near(s.time.x + s.time.width / 2, s.clock.width / 2, 1, "the time's middle");
            near(s.date.x + s.date.width / 2, s.clock.width / 2, 1, "the date's middle");
            // And idle again: the approved picture again.
            s.place.idle = true;
            waitForRendering(s);
            tryCompare(s.time, "x", 0);
            tryCompare(s.date, "x", 0);
            near(s.time.font.pointSize * 4 / 3, 139.3, 0.2, "the time's size in pixels");
        }

        function test_the_move_does_not_jump() {
            const s = screen(1920, 1080);
            s.place.duration = 200;
            s.place.idle = false;
            tryVerify(() => s.place.shown < 1 && s.place.shown > 0, 1000, "it is on the way");
            verify(s.clock.x > 1920 * 0.083 && s.clock.x < 960, "between the two places: " + s.clock.x);
            s.place.idle = true;        // turned back on the way
            tryCompare(s.place, "shown", 1, 2000);
            near(s.clock.x, 1920 * 0.083, 0.5, "back at the left");
            tryCompare(s.date, "x", 0);
        }
    }
}
