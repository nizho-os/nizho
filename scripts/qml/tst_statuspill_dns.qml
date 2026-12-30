import QtQuick
import QtTest
import "../../desktop/plasma-statuspill/contents/ui/Rows.js" as Rows

// The top bar's privacy list: what each DNS value from nizhod is shown as.
TestCase {
    name: "StatusPillDns"

    function test_a_vpn_dns_is_named_and_never_counted_as_configured() {
        compare(Rows.stateOf("dns", "VpnDns"), "Using the VPN's DNS")
        verify(Rows.stateOf("dns", "VpnDns") !== Rows.CONFIGURED)
        verify(Rows.stateOf("dns", "VpnDns") !== Rows.ATTENTION)
    }

    function test_the_other_values_have_their_words() {
        compare(Rows.stateOf("dns", "Encrypted"), Rows.CONFIGURED)
        compare(Rows.stateOf("dns", "ForcedPlaintext"), Rows.CHANGED_PLAIN)
        compare(Rows.stateOf("dns", "ServerUnreachable"), Rows.ATTENTION)
        compare(Rows.stateOf("dns", "Error"), Rows.ATTENTION)
        compare(Rows.stateOf("dns", "PausedForSignIn"), "Paused for sign-in")
        verify(Rows.isOut(Rows.PAUSED) && Rows.isOut(Rows.ATTENTION) && !Rows.isOut(Rows.UNAVAILABLE) && !Rows.isOut(Rows.CHANGED_PLAIN))
        compare(Rows.stateOf("dns", "Offline"), Rows.UNAVAILABLE)
        compare(Rows.stateOf("dns", "something new"), Rows.UNAVAILABLE)
    }
}
