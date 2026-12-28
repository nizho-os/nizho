import QtQuick

// The members ClockData and ZoneData name in their "plasma-api:" lines; check-plasma-api.py holds those against
// the real module in the image build.
QtObject {
    property date dateTime: new Date(2026, 11, 28, 10, 9)
    property bool trackSeconds: false
    property string timeZone: "Asia/Kolkata"
    property string timeZoneOffset: "UTC+05:30"
}
