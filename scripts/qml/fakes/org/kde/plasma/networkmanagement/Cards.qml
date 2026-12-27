pragma Singleton
import QtQuick

// The computer's network cards, one for every model there is: NetworkManager keeps one refresh rate for each card.
QtObject { property var rate: ({}) }
