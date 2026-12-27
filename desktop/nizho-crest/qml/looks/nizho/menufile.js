.pragma library

// The script files of the menu at the top right (org.nizho.quicksettings), whose folder is known only while Crest
// runs. Qt keeps every piece of QML that is made from a text for as long as the program runs, so each is made once.
var kept = ({})

function load(dir, name) {
    var file = dir + "/" + name
    if (!kept[file]) kept[file] = Qt.createQmlObject('import QtQml\nimport "' + file + '" as F\nQtObject { readonly property var it: F }', Qt.application, name).it
    return kept[file]
}
