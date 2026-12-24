#!/usr/bin/env bash
# Run INSIDE a booted Nizho test VM, as root:   sudo bash vm-test-dhcp-id.sh
#
# NEVER run this on a real computer: it loads mac80211_hwsim (three pretend Wi-Fi cards), makes network
# namespaces with their own DHCP servers, restarts NetworkManager and changes saved networks.
# It refuses to run outside a virtual machine.
#
# What it shows (the "VM checks to add" for the DHCPv6 identifier in
# docs/research NIZHO-JOIN-MENU-GUARDIAN-23DEC.md, numbers in the headings):
#   1. the test networks really offer DHCPv6 (a dnsmasq with --enable-ra in each namespace);
#   2. the request carries `hwaddr type 1` and the card's address of that moment, not the machine-ID form;
#   3. the same for a saved cable connection, a new one, and two Wi-Fi networks with different names,
#      whose two values differ;
#   4. the card's real (permanent) address is in no capture, IPv4 included, while made-up addresses are on;
#   5. on a network set to the real address the identifier follows it (so the capture would notice it);
#   6. the computer gets an IPv6 address and keeps it after a NetworkManager restart (and sleep, if the VM can);
#   7. a WireGuard connection still comes up, and the journal is not filled with a warning about it.
# It also checks patch 02 on the way: no computer name in any request.
#
# A profile saved BEFORE the update can only be shown across an update: run this with KEEP=1 before
# `bootc switch` (it then leaves its cable connection "nzh-id-cable" in place), and again after.
#
# Needs dnsmasq, tcpdump, iw, wpa_supplicant and wpa_passphrase in the VM. Takes about 4 minutes.
# TCPDUMP=/path names another tcpdump binary.

set -u
KEEP=${KEEP:-0}
TCPDUMP=${TCPDUMP:-tcpdump}
CAB=nzh-idc0; CAB_NS=nzh-id-r; CAB_PEER=nzh-idc1
WL=wlan0
W1_NS=nzh-id-w1; W1_IF=wlan1; W1_NAME=nzh-id-one
W2_NS=nzh-id-w2; W2_IF=wlan2; W2_NAME=nzh-id-two
PSK=nzh-id-pass-1
PASSN=0; FAILN=0; SKIPN=0
START=$(date '+%Y-%m-%d %H:%M:%S')

say()  { printf '%s\n' "$*"; }
pass() { PASSN=$((PASSN+1)); say "PASS  $1"; shift; for l in "$@"; do say "        $l"; done; }
fail() { FAILN=$((FAILN+1)); say "FAIL  $1"; shift; for l in "$@"; do say "        $l"; done; }
skip() { SKIPN=$((SKIPN+1)); say "SKIP  $1"; shift; for l in "$@"; do say "        $l"; done; }
info() { say "INFO  $1"; shift; for l in "$@"; do say "        $l"; done; }
head_() { say ""; say "== $* =="; }

[ "$(id -u)" = 0 ] || { say "run as root inside the test VM"; exit 2; }
systemd-detect-virt -q || { say "this is not a virtual machine; refusing to run"; exit 2; }
for tool in dnsmasq tcpdump iw wpa_supplicant wpa_passphrase nmcli ip; do command -v $tool >/dev/null || { say "missing: $tool"; exit 2; }; done

in_ns() { local ns=$1; shift; ip netns exec "$ns" "$@"; }
wait_for() { local n=$1; shift; while [ "$n" -gt 0 ]; do "$@" && return 0; sleep 1; n=$((n-1)); done; return 1; }
now_addr() { tr -d ':' < "/sys/class/net/$1/address"; }                    # as tcpdump prints it
has_v6() { ip -6 -o addr show dev "$1" scope global 2>/dev/null | grep -q "$2"; }

# One namespace that hands out IPv4 and IPv6 addresses on a card. RA with the "managed" flag, so the
# computer asks by DHCPv6 (a plain range with --enable-ra does that in dnsmasq).
server() { # namespace card ipv4-prefix ipv6-prefix
    in_ns "$1" ip addr replace "$3.1/24" dev "$2"; in_ns "$1" ip -6 addr replace "$4::1/64" dev "$2"
    in_ns "$1" dnsmasq --no-daemon --conf-file=/dev/null --port=0 --interface="$2" --bind-interfaces \
        --dhcp-leasefile="/run/nzh-id-$1.leases" --dhcp-range="$3.50,$3.150,10m" \
        --enable-ra --dhcp-range="$4::100,$4::1ff,64,10m" --log-dhcp >"/run/nzh-id-$1.log" 2>&1 &
    echo $! >> /run/nzh-id-pids
}

# Bring a connection up while capturing what the card sends to DHCP servers. Prints nothing; fills
# /run/nzh-id-cap-<tag>.txt (verbose text) for the checks below.
capture_up() { # tag card connection
    local out="/run/nzh-id-cap-$1.txt" pidf="/run/nzh-id-cap-$1.pid" cat_pid
    : > "$out"; rm -f "$pidf"
    # SELinux does not let tcpdump write a file under /run, also not one the shell opened for it.
    # It writes into a pipe and cat, in this script's domain, writes the file.
    { timeout 40 "$TCPDUMP" -lni "$2" -vvv -e 'udp dst port 547 or udp dst port 67' 2>&1 & echo $! > "$pidf"; wait; } | cat > "$out" &
    cat_pid=$!
    wait_for 10 grep -q 'listening on' "$out"
    sleep 1; nmcli connection up "$3" >/dev/null 2>&1; sleep 14
    kill "$(cat "$pidf")" 2>/dev/null; wait $cat_pid 2>/dev/null
}
# Says why a capture proves nothing; says nothing when tcpdump was listening.
cap_why() { # tag
    grep -q 'listening on' "/run/nzh-id-cap-$1.txt" 2>/dev/null && return 0
    if [ -s "/run/nzh-id-cap-$1.txt" ]; then echo "tcpdump did not start: $(head -1 "/run/nzh-id-cap-$1.txt")"
    else echo "the capture file is empty: tcpdump did not start, or SELinux kept its output out of the file"; fi
}
v6_requests() { grep -ciE 'dhcp6 (solicit|request|renew|rebind|confirm)' "/run/nzh-id-cap-$1.txt"; }
v4_requests() { grep -ciE 'DHCP-Message.*(Discover|Request)' "/run/nzh-id-cap-$1.txt"; }
# DHCPv6 identifiers only, printed as "(client-ID ...)". The IPv4 option "Client-ID (61)" is another thing.
duids()       { grep -oiE '\(client-ID [^)]*' "/run/nzh-id-cap-$1.txt" | tr -d '(' | sort -u; }
# A name that is SENT: IPv4 option 12 or 81 on its own line with a length, or the DHCPv6 option itself.
# The lists of options asked for ("Parameter-Request", "option-request") name them without either.
names_sent()  { grep -iE '^[[:space:]]*(Hostname|FQDN) \((12|81)\), length|\(Client-FQDN' "/run/nzh-id-cap-$1.txt"; }
# tcpdump prints the machine-ID form (DUID type 4) as "uuid".
machine_id()  { duids "$1" | grep -qiE 'client-ID (uuid|type 4)'; }
ALL_CAPS=""

# The checks every capture gets: DHCPv6 was really used, the identifier is the address of that moment,
# the machine-ID form is absent, and (patch 02) no name is sent.
judge() { # tag card what
    local tag=$1 dev=$2 what=$3 addr why; addr=$(now_addr "$dev"); ALL_CAPS="$ALL_CAPS $tag"
    why=$(cap_why "$tag"); [ -z "$why" ] || { fail "$what: no usable capture" "$why"; return; }
    if [ "$(v6_requests "$tag")" -gt 0 ]; then pass "$what: DHCPv6 requests were captured ($(v6_requests "$tag"))"; else fail "$what: no DHCPv6 request was captured: this network did not get the computer to use DHCPv6" "$(tail -3 "/run/nzh-id-cap-$tag.txt")"; return; fi
    if duids "$tag" | grep -qi "hwaddr type 1 $addr" && [ "$(duids "$tag" | wc -l)" = 1 ]; then pass "$what: the identifier is 'hwaddr type 1' with the card's address of that moment" "$(duids "$tag")"; else fail "$what: the identifier is not the card's current address ($addr)" "$(duids "$tag")"; fi
    machine_id "$tag" && fail "$what: the machine-ID form (type 4) was sent" || pass "$what: no machine-ID form (type 4)"
    [ "$(v4_requests "$tag")" -gt 0 ] && { grep -qiE "Client-ID.*ether $(sed 's/../&:/g; s/:$//' <<<"$addr")" "/run/nzh-id-cap-$tag.txt" && pass "$what: the IPv4 identifier is that address too" || info "$what: no IPv4 client identifier line matched the address" "$(grep -i 'Client-ID' "/run/nzh-id-cap-$tag.txt" | sort -u | head -2)"; }
    names_sent "$tag" >/dev/null && fail "$what: a name is sent in the request" "$(names_sent "$tag" | sort -u | head -2)" || pass "$what: no computer name in the requests"
}

cleanup() {
    say ""; say "== Cleaning up =="
    for c in nzh-id-cable-new nzh-id-wifi-one nzh-id-wifi-two nzh-id-wg; do nmcli connection delete "$c" >/dev/null 2>&1; done
    [ "$KEEP" = 1 ] && say "KEEP=1: the cable connection nzh-id-cable stays, for the run after the update" || nmcli connection delete nzh-id-cable >/dev/null 2>&1
    for p in $(cat /run/nzh-id-pids 2>/dev/null); do kill "$p" 2>/dev/null; done
    for ns in $CAB_NS $W1_NS $W2_NS; do [ -f "/run/nzh-id-$ns.pid" ] && kill "$(cat "/run/nzh-id-$ns.pid")" 2>/dev/null; ip netns del $ns 2>/dev/null; done
    ip link del $CAB 2>/dev/null
    modprobe -r mac80211_hwsim 2>/dev/null
    rm -f /run/nzh-id-*
    say "passed $PASSN, failed $FAILN, skipped $SKIPN"
    [ "$SKIPN" = 0 ] || say "A skipped check is not a passed one."
}
trap cleanup EXIT
trap 'exit 130' INT TERM

head_ "Set-up"
CONF=$(NetworkManager --print-config)
for want in ipv6.dhcp-duid=ll ipv6.dhcp-iaid=mac ipv4.dhcp-send-hostname=0 ipv6.dhcp-send-hostname=0; do
    printf '%s\n' "$CONF" | grep -qx "$want" && pass "NetworkManager reads $want" || fail "NetworkManager does not read $want"
done
info "made-up addresses" "$(printf '%s\n' "$CONF" | grep 'cloned-mac-address' | tr '\n' ' ')"
: > /run/nzh-id-pids
# A cable: a veth pair, the far end in a namespace with the servers.
ip netns add $CAB_NS; ip link add $CAB type veth peer name $CAB_PEER netns $CAB_NS
in_ns $CAB_NS ip link set lo up; in_ns $CAB_NS ip link set $CAB_PEER up
BORN=$(now_addr $CAB)      # the address the pretend cable card was made with
server $CAB_NS $CAB_PEER 10.91.0 fd91:0:0:1
nmcli device set $CAB managed yes >/dev/null 2>&1
# Two Wi-Fi networks with different names, each an access point in its own namespace.
modprobe mac80211_hwsim radios=3 || { fail "mac80211_hwsim could not be loaded"; exit 1; }
wait_for 15 test -d /sys/class/net/$WL/phy80211 || { fail "no $WL after loading mac80211_hwsim"; exit 1; }
REAL=$(tr -d ':' < /sys/class/net/$WL/address)      # read before NetworkManager changes it: the pretend card's own address
PERM=$(ethtool -P $WL 2>/dev/null | awk '{print $NF}' | tr -d ':'); [ -n "$PERM" ] && [ "$PERM" != 000000000000 ] && REAL=$PERM
n=0
for trio in "$W1_NS $W1_IF $W1_NAME" "$W2_NS $W2_IF $W2_NAME"; do
    set -- $trio; n=$((n+1))
    ip netns add "$1"; iw phy "$(cat "/sys/class/net/$2/phy80211/name")" set netns name "$1" || { fail "could not move $2 into $1"; exit 1; }
    in_ns "$1" ip link set lo up; in_ns "$1" ip link set "$2" up
    printf 'network={\n ssid="%s"\n mode=2\n frequency=%s\n key_mgmt=WPA-PSK\n proto=RSN\n pairwise=CCMP\n psk="%s"\n}\n' "$3" $((2407 + 5 * (1 + 5 * (n - 1)))) "$PSK" > "/run/nzh-id-$1.conf"
    in_ns "$1" wpa_supplicant -B -i"$2" -c "/run/nzh-id-$1.conf" -P "/run/nzh-id-$1.pid" >/dev/null 2>&1
    server "$1" "$2" "10.9$((n+1)).0" "fd91:0:0:$((n+1))"
done
sleep 3

head_ "A cable connection (1, 2, 3)"
if nmcli -g NAME connection show | grep -qx nzh-id-cable; then info "the cable connection nzh-id-cable existed before this run (KEEP=1 earlier): this is the profile saved before"; else
    nmcli connection add type ethernet ifname $CAB con-name nzh-id-cable autoconnect no >/dev/null; fi
capture_up cable1 $CAB nzh-id-cable; judge cable1 $CAB "saved cable connection"
wait_for 20 has_v6 $CAB fd91:0:0:1: && pass "the computer got an IPv6 address from the DHCPv6 server (6)" "$(ip -6 -o addr show dev $CAB scope global | awk '{print $4}' | tr '\n' ' ')" || fail "no IPv6 address from the DHCPv6 server" "$(tail -3 /run/nzh-id-$CAB_NS.log)"
[ "$(now_addr $CAB)" != "$BORN" ] && pass "the cable card runs with a made-up address" || info "the cable card kept the address it was made with (a veth has no permanent address; see the Wi-Fi check for the real one)"
FIRST=$(duids cable1)
nmcli connection down nzh-id-cable >/dev/null 2>&1
capture_up cable2 $CAB nzh-id-cable; judge cable2 $CAB "the same cable connection, a second time"
[ -n "$FIRST" ] && [ "$(duids cable2)" = "$FIRST" ] && pass "the same saved cable connection sends the same identifier each time" || fail "the identifier changed between two connections of one saved cable connection" "$FIRST / $(duids cable2)"
nmcli connection down nzh-id-cable >/dev/null 2>&1
nmcli connection add type ethernet ifname $CAB con-name nzh-id-cable-new autoconnect no >/dev/null
capture_up cablenew $CAB nzh-id-cable-new; judge cablenew $CAB "a new cable connection"
[ "$(duids cablenew)" != "$FIRST" ] && info "a second saved cable connection has its own address and identifier (so 'usually all the same', not 'all')" "$FIRST / $(duids cablenew)" || info "the second saved cable connection sends the same identifier as the first"

head_ "The address is kept after a NetworkManager restart, and after sleep (6)"
V6=$(ip -6 -o addr show dev $CAB scope global | awk '{print $4}' | grep fd91 | head -1)
systemctl restart NetworkManager; sleep 6; nmcli device set $CAB managed yes >/dev/null 2>&1
nmcli -g GENERAL.CONNECTION device show $CAB | grep -q nzh-id-cable || nmcli connection up nzh-id-cable-new >/dev/null 2>&1
wait_for 30 has_v6 $CAB "${V6%/*}" && pass "the same IPv6 address after a NetworkManager restart" "$V6" || fail "the IPv6 address was not kept over a NetworkManager restart" "before $V6, now $(ip -6 -o addr show dev $CAB scope global | awk '{print $4}' | tr '\n' ' ')"
if grep -qw mem /sys/power/state 2>/dev/null && command -v rtcwake >/dev/null; then
    rtcwake -m mem -s 15 >/dev/null 2>&1; sleep 10
    wait_for 30 has_v6 $CAB "${V6%/*}" && pass "the same IPv6 address after sleep" || fail "the IPv6 address was not kept over sleep"
else skip "this VM cannot sleep: do the sleep part on a laptop"; fi
nmcli connection down nzh-id-cable-new >/dev/null 2>&1; nmcli connection down nzh-id-cable >/dev/null 2>&1

head_ "Two Wi-Fi networks with different names (3)"
nmcli device wifi rescan ifname $WL >/dev/null 2>&1; sleep 5
for pair in "one $W1_NAME" "two $W2_NAME"; do
    set -- $pair
    nmcli connection add type wifi ifname $WL con-name "nzh-id-wifi-$1" autoconnect no ssid "$2" wifi-sec.key-mgmt wpa-psk wifi-sec.psk "$PSK" >/dev/null
    capture_up "wifi$1" $WL "nzh-id-wifi-$1"; judge "wifi$1" $WL "Wi-Fi network $2"
    eval "ADDR_$1=$(now_addr $WL)"
    nmcli connection down "nzh-id-wifi-$1" >/dev/null 2>&1
done
[ -n "$(duids wifione)" ] && [ "$(duids wifione)" != "$(duids wifitwo)" ] && pass "the two Wi-Fi networks see different identifiers" "$(duids wifione) / $(duids wifitwo)" || fail "the two Wi-Fi networks see the same identifier" "$(duids wifione)"
capture_up wifione2 $WL nzh-id-wifi-one; judge wifione2 $WL "Wi-Fi network $W1_NAME, a second time"
[ -n "$(duids wifione)" ] && [ "$(duids wifione2)" = "$(duids wifione)" ] && pass "one Wi-Fi network sees the same identifier each time" || fail "the identifier changed on the same Wi-Fi network" "$(duids wifione) / $(duids wifione2)"
nmcli connection down nzh-id-wifi-one >/dev/null 2>&1

head_ "The real address is in no capture (4)"
[ "$ADDR_one" != "$REAL" ] && [ "$ADDR_two" != "$REAL" ] && pass "the Wi-Fi card ran with made-up addresses (real: $REAL)" || fail "the Wi-Fi card ran with its real address" "$ADDR_one $ADDR_two"
LEAK=""; BLIND=""
for tag in $ALL_CAPS; do
    [ -z "$(cap_why "$tag")" ] && [ $(( $(v4_requests "$tag") + $(v6_requests "$tag") )) -gt 0 ] || BLIND="$BLIND $tag"
    grep -qiE "$REAL|$(sed 's/../&:/g; s/:$//' <<<"$REAL")" "/run/nzh-id-cap-$tag.txt" && LEAK="$LEAK $tag"
done
if [ -n "$LEAK" ]; then fail "the real address appears in:$LEAK"
elif [ -n "$BLIND" ] || [ -z "$ALL_CAPS" ]; then fail "no DHCP request in these captures, so they cannot show that the real address is absent:$BLIND"
else pass "the real address appears in none of the $(set -- $ALL_CAPS; echo $#) captures, IPv4 and IPv6"; fi

head_ "A network set to the real address (5)"
nmcli connection modify nzh-id-wifi-two wifi.cloned-mac-address permanent
capture_up wifireal $WL nzh-id-wifi-two
if [ "$(now_addr $WL)" = "$REAL" ]; then
    duids wifireal | grep -qi "hwaddr type 1 $REAL" && pass "with the real address chosen, the identifier is made from the real address (and the capture shows it)" "$(duids wifireal)" || fail "with the real address chosen, the identifier is something else" "$(duids wifireal)"
else skip "the card did not take its real address for this check" "now $(now_addr $WL), real $REAL"; fi
nmcli connection down nzh-id-wifi-two >/dev/null 2>&1

head_ "WireGuard (7)"
KEY=$(python3 -c 'import base64, os; print(base64.b64encode(os.urandom(32)).decode())')
if nmcli connection add type wireguard ifname nzh-id-wg con-name nzh-id-wg autoconnect no wireguard.private-key "$KEY" ipv4.method manual ipv4.addresses 10.94.0.2/24 >/dev/null 2>&1; then
    nmcli connection up nzh-id-wg >/dev/null 2>&1 && pass "a WireGuard connection comes up" || fail "the WireGuard connection did not come up" "$(journalctl -b -u NetworkManager --since "-30s" --no-pager | tail -3)"
    sleep 5; N=$(journalctl -u NetworkManager --since "$START" --no-pager | grep -c 'missing link-layer address')
    [ "$N" -le 2 ] && pass "the journal has $N 'missing link-layer address' warnings" || fail "the journal has $N 'missing link-layer address' warnings"
    nmcli connection down nzh-id-wg >/dev/null 2>&1
else skip "a WireGuard connection could not be made here"; fi

[ "$FAILN" = 0 ] && [ "$SKIPN" = 0 ]
