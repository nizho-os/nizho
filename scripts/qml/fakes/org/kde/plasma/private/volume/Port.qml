import QtQuick

// The numbers of the real type. Its "Unknown" (0) is in both lists, which QML does not allow here.
QtObject {
    enum Type { Unknown, AUX, Speaker, Headphones, Line, Mic, Headset, Handset, Earpiece, SPDIF, HDMI }
    enum Availability { NotKnown, Available, Unavailable }
}
