import QtQuick

// Stand-in for KDE's barcode item, for tests.
Rectangle {
    enum BarcodeType { Null, QRCode }
    property string content
    property int barcodeType
    property color foregroundColor
    property color backgroundColor
    color: "#cccccc"
}
