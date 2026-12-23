import QtQuick

QtObject {
    enum ChargeState { NoCharge, Charging, Discharging, FullyCharged }
    property bool hasInternalBatteries: true
    property int percent: 72
    property int state: 2
    property bool pluggedIn: false
    property double smoothedRemainingMsec: 11400000     // 3 h 10 min
}
