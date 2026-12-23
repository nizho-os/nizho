import QtQuick

// Made-up networks. ConnectionState 2 = Activated, Type 14 = Wireless, 13 = Wired, 11 = Vpn; ItemType 1 = a
// saved connection in range, 2 = a network seen but not saved; SecurityType as in Enums.qml.
ListModel {
    id: list
    property var rates: []
    function setDeviceStatisticsRefreshRateMs(path, ms) { rates.push([path, ms]) }

    Component.onCompleted: {
        var row = function (name, state, type, item, security, signal, path) {
            list.append({ ItemUniqueName: name, Ssid: name, ConnectionState: state, Type: type, ItemType: item,
                          SecurityType: security, Signal: signal, ConnectionPath: path, DevicePath: "/dev/0",
                          SpecificPath: "/ap/" + name, RxBytes: 0, TxBytes: 0,
                          ConnectionDetailsModel: [{ detailLabel: "Band", detailValue: "5 GHz" },
                                                   { detailLabel: "IPv4 Address", detailValue: "192.168.1.24" }] })
        }
        row("Kaveri-5G", 2, 14, 1, 7, 82, "/c/1")
        row("Kaveri-Guest", 0, 14, 1, 7, 78, "/c/2")
        row("Nila-Home", 0, 14, 2, 7, 55, "")
        row("Corner Bakery", 0, 14, 2, 1, 50, "")
        row("Vaigai Street 14", 0, 14, 2, 7, 20, "")
        row("Office VPN", 0, 11, 1, 0, 0, "/c/3")
    }
}
