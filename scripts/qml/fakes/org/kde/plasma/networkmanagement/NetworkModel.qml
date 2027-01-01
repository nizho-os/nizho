import QtQuick

// Made-up networks. ConnectionState 2 = Activated, Type 14 = Wireless, 13 = Wired, 11 = Vpn; ItemType 1 = a
// saved connection in range, 2 = a network seen but not saved; SecurityType as in Enums.qml.
ListModel {
    id: list
    property var rates: []
    function setDeviceStatisticsRefreshRateMs(path, ms) { rates.push([path, ms]); Cards.rate[path] = ms }

    // What KDE lists, in its order and words: first a heading without a value.
    function details(type) {
        var rows = type === 14 ? [["", ""], ["Access Point (SSID)", "Made up"], ["Signal Strength", "82%"], ["Security Type", "WPA2-PSK"],
                                  ["Connection Speed", "585 MBit/s"], ["Frequency", "5.18 GHz (Channel 36)"], ["BSSID", "02:00:00:00:00:01"]]
                               : [["", ""], ["Connection Speed", "1 GBit/s"]]
        return rows.concat([["MAC Address", "02:00:00:00:00:02"], ["", ""], ["IPv4 Address", "192.168.1.24"], ["IPv4 Default Gateway", "192.168.1.1"],
                            ["IPv4 Primary Nameserver", "192.168.1.1"]])
            .map(function (r) { return { detailLabel: r[0], detailValue: r[1] } })
    }

    Component.onCompleted: {
        var row = function (name, state, type, item, security, signal, path) {
            list.append({ ItemUniqueName: name, Ssid: name, ConnectionState: state, Type: type, ItemType: item,
                          SecurityType: security, Signal: signal, ConnectionPath: path, DevicePath: "/dev/0",
                          SpecificPath: "/ap/" + name,
                          Uuid: path === "" ? "" : "0f1e2d3c-4b5a-6978-8796-a5b4c3d2e10" + path.slice(-1), RxBytes: 0, TxBytes: 0,
                          ConnectionDetailsModel: list.details(type) })
        }
        row("Home-5G", 2, 14, 1, 7, 82, "/c/1")
        row("Home-Guest", 0, 14, 1, 7, 78, "/c/2")
        row("Nila-Home", 0, 14, 2, 7, 55, "")
        row("Corner Bakery", 0, 14, 2, 1, 50, "")
        row("Vaigai Street 14", 0, 14, 2, 7, 20, "")
        row("Office VPN", 0, 11, 1, 0, 0, "/c/3")
    }
}
