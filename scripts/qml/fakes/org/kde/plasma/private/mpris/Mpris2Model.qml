// Stand-in for Plasma's music player list, for tests: one made-up player, none when `currentPlayer` is null.
// A plain object: QML cannot declare the capitalised methods the real one has.
import QtQuick

QtObject {
    id: model
    property var pressed: []
    property var currentPlayer: make(2)

    function make(status) {
        return { track: "Nila Vellai", artist: "Thendral", identity: "Elisa", playbackStatus: status,
                 canGoPrevious: true, canGoNext: true, canPause: true, canPlay: true,
                 Previous: function () { model.pressed = model.pressed.concat("previous") },
                 Next: function () { model.pressed = model.pressed.concat("next") },
                 PlayPause: function () { model.currentPlayer = model.make(status === 2 ? 3 : 2) } }
    }
}
