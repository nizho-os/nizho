// Stand-in for Plasma's clipboard history, for tests.
import QtQuick

QtObject {
    property int configured: 0
    function configure() { configured++ }
}
