// Where the lock screen's clock stands, and how large it is.
//
// With only the clock on screen (idle) the time and the date start on one left line, at the size of the approved
// picture (nizho-pictures/15-settings-overview/7-lock-screen-*.png, 1920x1080: figures 139 px, date 34 px, from
// 8.3 % of the width, figures' top at 27.1 % of the height). The sizes follow the screen, so a small screen
// and a large one show the same picture, at any scale. When the password field appears the clock goes back to
// where and how KDE draws it: nothing of that state is changed.
//
// KDE's clock (org.kde.breeze.components, Clock.qml) is a column of two labels, the time and then the date. They
// are told their size and side from here; nizho-lockscreen-patch.py puts this beside the clock.
import QtQuick
import QtQuick.Layouts
import QtQuick.Window

Item {
    id: place

    required property Item clock        // KDE's clock
    required property Item area         // the screen
    property bool idle: true            // only the clock shows
    property real passwordY: 0          // the clock's top with the password field, as KDE works it out
    property int duration: 200          // of the move between the two; 0 with animations off

    // 1 with only the clock, 0 with the password field, and the way between while it moves.
    property real shown: idle ? 1 : 0
    Behavior on shown {
        enabled: place.duration > 0
        NumberAnimation { duration: place.duration; easing.type: Easing.OutCubic }
    }

    readonly property Item time: clock.children.length > 0 ? clock.children[0] : null
    readonly property Item date: clock.children.length > 1 ? clock.children[1] : null
    // A screen that stands upright is measured by its width, so "10:27 PM" and a long date still fit.
    readonly property real base: Math.min(area.height, area.width * 0.5625)
    readonly property real timePixels: base * 0.129
    readonly property real datePixels: base * 0.0315
    // KDE's own sizes, in points, as found at the start.
    property real timePoints: 0
    property real datePoints: 0
    property real gap: 0                // between the two lines; none in the approved picture
    // KDE narrows the time's letters by a fixed 3 pixels. That fits the approved picture at 1080 lines; a smaller
    // or larger time gets its share, or "10:27 PM" would run together on a small screen.
    property real letters: 0
    property real words: 0
    property bool ready: false

    // The clock's place: the figures' top is a quarter of their size under the label's top.
    // On whole pixels of the screen, so the text stays sharp at every scale.
    readonly property real clockX: whole(shown * area.width * 0.083 + (1 - shown) * (area.width - clock.width) / 2)
    readonly property real clockY: whole(shown * (area.height * 0.271 - timePixels * 0.242) + (1 - shown) * passwordY)

    visible: false
    width: 0
    height: 0

    function whole(value) {
        const ratio = place.Window.window ? place.Window.window.devicePixelRatio : 1;
        return Math.round(value * ratio) / ratio;
    }

    function between(from, to) {
        return from + (to - from) * shown;
    }

    function apply() {
        if (!ready || !time || !date || base <= 0) {
            return;
        }
        // 96 points of the screen an inch: a point is 4/3 of a pixel, at every scale.
        time.font.pointSize = Math.max(1, between(timePoints, timePixels * 0.75));
        date.font.pointSize = Math.max(1, between(datePoints, datePixels * 0.75));
        time.font.letterSpacing = between(letters, letters * base / 1080);
        time.font.wordSpacing = between(words, words * base / 1080);
        clock.spacing = between(gap, 0);
        const labels = [time, date];
        for (const label of labels) {
            // Centred as KDE has them, or from the left; on the way the narrower one slides, it does not jump.
            label.Layout.alignment = shown > 0 ? Qt.AlignLeft : Qt.AlignHCenter;
            label.Layout.leftMargin = shown > 0 ? Math.max(0, (1 - shown) * (clock.width - label.implicitWidth) / 2) : 0;
        }
    }

    onShownChanged: apply()
    onBaseChanged: apply()
    Component.onCompleted: {
        if (time && date) {
            timePoints = time.font.pointSize;
            datePoints = date.font.pointSize;
            gap = clock.spacing;
            letters = time.font.letterSpacing;
            words = time.font.wordSpacing;
            // The time in a light weight, as on the sign-in screen (KDE draws it DemiBold).
            time.font.weight = Font.Light;
            ready = true;
            apply();
        }
    }
}
