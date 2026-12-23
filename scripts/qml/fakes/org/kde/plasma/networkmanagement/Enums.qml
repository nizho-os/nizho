import QtQuick

QtObject {
    enum ConnectionStatus { UnknownState, Activating, Activated }
    enum ConnectionType { Vpn = 11, Wired = 13, Wireless = 14 }
    enum SecurityType { UnknownSecurity, NoneSecurity, StaticWep, DynamicWep, Leap, WpaPsk, WpaEap, Wpa2Psk, Wpa2Eap, SAE, Wpa3SuiteB192, OWE }
}
