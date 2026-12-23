// A code to scan, drawn by KDE's own barcode module. The text stays in memory.
//
// plasma-api: org.kde.prison Barcode content barcodeType QRCode
//
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import org.kde.prison as Prison

Prison.Barcode {
    property string code
    content: code
    barcodeType: Prison.Barcode.QRCode
    foregroundColor: "#111111"
    backgroundColor: "#ffffff"
}
