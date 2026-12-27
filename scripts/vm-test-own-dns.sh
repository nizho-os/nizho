#!/usr/bin/env bash
# Run INSIDE a booted Nizho test VM, as root:
#     sudo bash vm-test-own-dns.sh [PART ...]
#
# NEVER run this on a real computer: it changes the cable connection's DNS settings (and puts
# them back), takes its DNS server away for some minutes and restarts nizhod and the resolver.
#
# What it checks: on a network where the person allowed unencrypted DNS, the network's own DNS
# server is the ONLY one asked; nowhere else is it asked; and nizhod says what is asked and
# when that server does not answer. Counted in packet captures on the cable, not in settings.
#
# It needs a second computer on the VM's network, 10.0.2.53, which the host plays: a DNS server
# without encryption that answers example.com with 0.0.0.0 (a blocked name) and every other
# name with 10.66.66.66, and that takes "delay MILLISECONDS" and "dns on|off" in a UDP packet
# on port 47003 of the host (10.0.2.2 from here). PEER= and PEER_CTL= name others.
# The part "two" also needs dnsmasq in the VM.
#
# Parts, each can be started on its own by name; without a name all but the reboot ones run
# (about 18 minutes):
#   typed     a server typed in: asked at once and alone, over a restart too            3 min
#   own       allowed: 50 made-up names, all at the own server, none at 9.9.9.9         2 min
#   blocked   a name the own server blocks, 50 times at 0, 20 and 100 ms delay          2 min
#   stopped   the own server stops answering and comes back                             3 min
#   move      from there to a network that was not allowed, and back                    2 min
#   two       a second network, not allowed, beside it: the one that carries the
#             traffic decides which server is asked                                     5 min
#   split     a VPN for its own domain only beside it, and who can read what            1 min
#   vpn       a VPN for all names beside a typed server: only the VPN's is asked        2 min
#   restarts  nizhod, the resolver and NetworkManager's settings in the middle          2 min
#   reboot-before, restart the VM, then reboot-after
# Afterwards run all of vm-test-vpn-dns.sh too: a VPN with its own DNS has to win as before.
#
# Each packet capture also holds two UDP packets the script sends to 192.0.2.53 port 9, before
# and after the lookups. A capture without both proves nothing and its checks fail.

set -u
LOG=/var/log/nizho/privacy.jsonl
PEER=${PEER:-10.0.2.53}
PEER_CTL=${PEER_CTL:-10.0.2.2 47003}
MARK=192.0.2.53
TCPDUMP=${TCPDUMP:-tcpdump}
CAP=/run/nzh-own-cap.txt
SAVED=/var/tmp/nzh-own-saved
OTHER='nzh own: other'          # a second connection for the same cable, not allowed
SECOND=nzh0                     # a second network beside it
FAR=nzh-own-far                 # the router of that network, in a network namespace
FAR_PID=/run/nzh-own-far.pid
SPLIT=nzhwg0                    # a VPN for its own domain
FIELDS='connection.dns-over-tls ipv4.dns ipv4.dns-search ipv4.ignore-auto-dns ipv6.dns ipv6.dns-search ipv6.ignore-auto-dns'
PASSN=0; FAILN=0; SKIPN=0
[ $# -gt 0 ] || set -- typed own blocked stopped move two split vpn restarts

say()  { printf '%s\n' "$*"; }
pass() { PASSN=$((PASSN+1)); say "PASS  $1"; shift; for l in "$@"; do say "        $l"; done; }
fail() { FAILN=$((FAILN+1)); say "FAIL  $1"; shift; for l in "$@"; do say "        $l"; done; }
skip() { SKIPN=$((SKIPN+1)); say "SKIP  $1"; shift; for l in "$@"; do say "        $l"; done; }
info() { say "INFO  $1"; shift; for l in "$@"; do say "        $l"; done; }
check() { local what=$1; shift; if "$@"; then pass "$what"; else fail "$what"; fi; }

[ "$(id -u)" = 0 ] || { say "run as root inside the test VM"; exit 2; }
systemd-detect-virt --vm -q || { say "this is not a virtual machine; refusing to run"; exit 2; }
for tool in nmcli resolvectl busctl ip python3 "$TCPDUMP"; do command -v "$tool" >/dev/null || { say "missing: $tool"; exit 2; }; done
systemctl is-active -q nizhod || { say "nizhod is not running"; exit 2; }
CABLE=$(ip -4 route show default | sed -n 's/.* dev \([^ ]*\).*/\1/p' | head -1)
[ -n "$CABLE" ] || { say "no default route: the VM needs a network"; exit 2; }

status()     { busctl get-property org.nizho.nizhod /org/nizho/nizhod org.nizho.nizhod DnsStatus 2>/dev/null | cut -d'"' -f2; }
# One field of nizhod's DNS entry for a network card: entry DEVICE FIELD
entry()      { busctl --json=short get-property org.nizho.nizhod /org/nizho/nizhod org.nizho.nizhod Settings 2>/dev/null | entry_field "$1" "$2"; }
entry_field() { python3 -I -c 'import json, sys
for e in json.load(sys.stdin)["data"]:
    if e["id"] == "dns" and e.get("dev") == sys.argv[1]: print(e.get(sys.argv[2], ""))' "$1" "$2" 2>/dev/null; }
entry_is()   { [ "$(entry "$1" "$2")" = "$3" ]; }
global_all() { resolvectl domain 2>/dev/null | sed -n 's/^Global: *//p' | tr ' ' '\n' | grep -qxF '~.'; }
no_global_all() { ! global_all; }
link_dns()   { resolvectl dns "$CABLE" 2>/dev/null | sed 's/^[^:]*: *//'; }
is_status()  { [ "$(status)" = "$1" ]; }
only_own()   { no_global_all && is_status ForcedPlaintext; }
usual()      { global_all && is_status Encrypted; }
# within SECONDS COMMAND...: waits until it succeeds and leaves the seconds in TOOK.
within()     { local limit=$1 t0; shift; t0=$(date +%s); while :; do "$@" && { TOOK=$(($(date +%s)-t0)); return 0; }; TOOK=$(($(date +%s)-t0)); [ "$TOOK" -ge "$limit" ] && return 1; sleep 0.5; done; }
peer()       { python3 -I -c 'import socket, sys
s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM); s.settimeout(5)
s.sendto(" ".join(sys.argv[3:]).encode(), (sys.argv[1], int(sys.argv[2]))); sys.exit(s.recv(100) != b"ok")' $PEER_CTL "$@" 2>/dev/null; }
drifts()     { tail -n +"$((LOG_START+1))" "$LOG" 2>/dev/null | grep '"cat":"dns"' | grep -c '"ev":"drift"'; }

CABLE_UUID=
save_cable() {
    [ -e "$SAVED" ] && { CABLE_UUID=$(head -1 "$SAVED"); return 0; }
    CABLE_UUID=$(nmcli -g GENERAL.CON-UUID device show "$CABLE" 2>/dev/null)
    [ -n "$CABLE_UUID" ] || return 1
    local f; { echo "$CABLE_UUID"; for f in $FIELDS; do nmcli --escape no -g "$f" connection show uuid "$CABLE_UUID" | sed 's/ (.*//' | head -1; done; } > "$SAVED"
}
restore_cable() {
    [ -e "$SAVED" ] || return 0
    local f value args=() lines; mapfile -t lines < "$SAVED"
    local i=1; for f in $FIELDS; do value=${lines[$i]:-}; args+=("$f" "$value"); i=$((i+1)); done
    nmcli connection modify uuid "${lines[0]}" "${args[@]}" && rm -f "$SAVED"
    nmcli connection up uuid "${lines[0]}" >/dev/null 2>&1
}
# The cable with the own server typed in: typed_in no (as after "Allow on this network only") or default.
# With "automatic" the network's own list of servers stays in use beside it, and it is not the only one meant.
typed_in()   {
    local search='' ignore=yes; [ "${2:-}" = automatic ] && ignore=no; [ "$1" = no ] && search='~.'
    nmcli connection modify uuid "$CABLE_UUID" connection.dns-over-tls "$1" ipv4.dns "$PEER" ipv4.ignore-auto-dns "$ignore" ipv4.dns-search "$search" ipv6.ignore-auto-dns "$ignore" ipv6.dns '' ipv6.dns-search ''
    nmcli connection up uuid "$CABLE_UUID" >/dev/null 2>&1 || fail "the cable connection starts"
}
allowed()    { typed_in no; within 100 only_own || fail "$1: the own server is the only one asked before the part (status $(status))"; }

# A second network as a stranger's one is: a cable to a router that gives out an address, the way out
# and a DNS server by DHCP. A server typed into the connection would count as the person's choice, and
# without a way out the resolver does not use the network. The cable stays the way for all traffic.
second_up()  {
    second_gone
    ip netns add "$FAR" && ip link add "$SECOND" type veth peer name nzh1 netns "$FAR" || return 1
    ip -n "$FAR" addr add 10.77.0.1/24 dev nzh1 && ip -n "$FAR" link set nzh1 up || return 1
    ip netns exec "$FAR" dnsmasq --conf-file=/dev/null --pid-file="$FAR_PID" --interface=nzh1 --bind-interfaces --no-resolv --no-hosts \
        --address=/#/10.77.0.9 --dhcp-range=10.77.0.10,10.77.0.20,1h --dhcp-option=6,10.77.0.1 --dhcp-leasefile=/run/nzh-own-far.leases || return 1
    nmcli device set "$SECOND" managed yes
    nmcli connection add type ethernet ifname "$SECOND" con-name "$SECOND" autoconnect no ipv4.method auto ipv4.route-metric 500 ipv6.method disabled >/dev/null &&
        nmcli connection up "$SECOND" >/dev/null 2>&1
}
second_gone() {
    nmcli connection delete "$SECOND" >/dev/null 2>&1
    [ -s "$FAR_PID" ] && kill "$(cat "$FAR_PID")" 2>/dev/null
    ip link delete "$SECOND" 2>/dev/null; ip netns delete "$FAR" 2>/dev/null; rm -f "$FAR_PID" /run/nzh-own-far.leases
}

CAP_PID=; KEEP=
cleanup() {
    [ -n "$CAP_PID" ] && kill "$CAP_PID" "$(cat "$CAP.pid" 2>/dev/null)" 2>/dev/null
    rm -f "$CAP" "$CAP.pid"
    peer dns on; peer delay 0
    [ -n "$KEEP" ] && return 0
    nmcli connection delete "$SPLIT" >/dev/null 2>&1; second_gone
    restore_cable
    nmcli connection delete "$OTHER" >/dev/null 2>&1
}
trap cleanup EXIT

# Says why the capture proves nothing; says nothing when it is usable.
cap_why() { # file
    if ! grep -q 'listening on' "$1" 2>/dev/null; then echo "tcpdump did not start: $(head -1 "$1" 2>/dev/null)"
    elif [ "$(grep -c " > ${MARK//./\\.}\.9:" "$1")" -lt 2 ]; then echo "the capture lacks the script's two marker packets"
    fi
}
send_mark() { { echo nzh > "/dev/udp/$MARK/9"; } 2>/dev/null; }
# A check that rests on the last capture.
packet_check() { local what=$1; shift; if [ -n "$CAP_WHY" ]; then fail "$what" "no usable capture: $CAP_WHY"; else check "$what" "$@"; fi; }
# capture COMMAND...: runs it while the cable is captured. Sets USUAL (packets to 9.9.9.9 port 853),
# OWN (questions to the own server), PLAIN (questions on port 53 to anybody) and CAP_WHY.
capture() {
    : > "$CAP"; rm -f "$CAP.pid"
    # SELinux does not let tcpdump write a file under /run: a pipe and cat do it.
    { "$TCPDUMP" -nn -i "$CABLE" -l "port 53 or port 853 or (udp and dst host $MARK and port 9)" 2>&1 & echo $! > "$CAP.pid"; wait; } | cat > "$CAP" &
    CAP_PID=$!
    local _; for _ in $(seq 20); do grep -q 'listening on' "$CAP" && break; sleep 0.5; done
    sleep 1; send_mark
    "$@"
    sleep 2; send_mark; sleep 1
    kill "$(cat "$CAP.pid")" 2>/dev/null; wait "$CAP_PID" 2>/dev/null; CAP_PID=
    CAP_WHY=$(cap_why "$CAP"); count_packets
}
count_packets() {
    USUAL=$(grep -c ' > 9\.9\.9\.9\.853:' "$CAP")
    OWN=$(grep -c " > ${PEER//./\\.}\.53:" "$CAP")
    PLAIN=$(grep -cE ' > [0-9a-f.:]+\.53:' "$CAP")
}
# Made-up names, so no cache and no other program has them. ANSWERS counts what the own server
# answers. NAMES_ASKED counts how many of them are in the capture on their way to it.
made_up()    { # how many
    RUN=$(tr -dc a-z0-9 < /dev/urandom | head -c 8); ANSWERS=0; local i
    for i in $(seq "$1"); do timeout 10 resolvectl query --cache=no --legend=no -t A "n$i-$RUN.example.net" 2>/dev/null | grep -q '10\.66\.66\.66' && ANSWERS=$((ANSWERS+1)); done
}
names_asked() { grep " > ${PEER//./\\.}\.53:" "$CAP" | grep -o "n[0-9]*-$RUN\.example\.net" | sort -u | wc -l; }

begin() { say ""; say "== $1 =="; LOG_START=$(wc -l < "$LOG" 2>/dev/null || echo 0); peer dns on; peer delay 0; }
no_drift() { check "$1 no drift event for DNS in this part ($(drifts))" [ "$(drifts)" = 0 ]; }

part_typed() {
    begin typed
    # A choice is told once: forget what an earlier run was told.
    systemctl stop nizhod; rm -f /var/lib/nizhod/record.toml; systemctl start nizhod
    typed_in default automatic
    if within 75 entry_is "$CABLE" typed_used no; then pass "typed 1 beside the network's automatic servers it is not used, and nizhod says so, after $TOOK s"; else fail "typed 1 beside the network's automatic servers it is not used" "$(entry "$CABLE" typed_used)"; fi
    capture made_up 5
    packet_check "typed 2 no question on port 53 ($PLAIN), and the usual server is asked ($USUAL packets)" [ "$PLAIN:$((USUAL > 0))" = 0:1 ]
    typed_in default
    # Nothing was allowed: typing it in, with automatic DNS off, is the choice.
    if within 100 only_own && [ "$TOOK" -le 10 ]; then pass "typed 3 used alone $TOOK s after the connection came up"; else fail "typed 3 used alone within 10 s ($TOOK s)" "status $(status)"; fi
    capture made_up 20
    packet_check "typed 4 nothing to 9.9.9.9 ($USUAL packets), 20 names at $PEER ($(names_asked))" [ "$USUAL:$(names_asked)" = 0:20 ]
    check "typed 5 the entry: here $(entry "$CABLE" here), encrypted $(entry "$CABLE" encrypted)" [ "$(entry "$CABLE" here):$(entry "$CABLE" encrypted)" = typed:no ]
    check "typed 6 the saved connection was not changed ($(nmcli -g connection.dns-over-tls connection show uuid "$CABLE_UUID"))" [ -z "$(nmcli -g ipv4.dns-search connection show uuid "$CABLE_UUID")" ]
    check "typed 7 the change was told once ($(told))" [ "$(told)" = 1 ]
    systemctl restart nizhod; sleep 5
    within 100 only_own; check "typed 8 after a restart of nizhod it is the only one ($(status)) and not told again ($(told))" [ "$(told):$(status)" = 1:ForcedPlaintext ]
    no_drift typed
}
told() { tail -n +"$((LOG_START+1))" "$LOG" 2>/dev/null | grep '"cat":"dns"' | grep -c '"ev":"choice"'; }

part_own() {
    begin own; typed_in default automatic; within 100 usual || fail "own 0 the usual state first"
    typed_in no
    # Nobody is asked to check here: NetworkManager's "up" has to do it.
    if within 100 no_global_all && [ "$TOOK" -le 10 ]; then pass "own 1 the usual server is out $TOOK s after the connection came up"; else fail "own 1 the usual server is out within 10 s" "after $TOOK s; without the recheck it takes up to 60 s"; fi
    check "own 2 the status says it is not encrypted ($(status))" is_status ForcedPlaintext
    capture made_up 50
    packet_check "own 3 nothing to 9.9.9.9 ($USUAL packets)" [ "$USUAL" = 0 ]
    packet_check "own 4 all 50 made-up names went to $PEER ($(names_asked))" [ "$(names_asked)" = 50 ]
    check "own 5 all 50 were answered there ($ANSWERS)" [ "$ANSWERS" = 50 ]
    if within 75 entry_is "$CABLE" test answered; then pass "own 6 nizhod's test lookup was answered, after $TOOK s"; else fail "own 6 nizhod's test lookup was answered"; fi
    check "own 7 the entry: $(entry "$CABLE" in_use), typed server used $(entry "$CABLE" typed_used), usual $(entry "$CABLE" usual)" \
        [ "$(entry "$CABLE" in_use):$(entry "$CABLE" typed_used):$(entry "$CABLE" usual)" = "$PEER:yes:no" ]
    no_drift own
}

blocked_50() { local _ a; ZERO=0; REAL=0; for _ in $(seq 50); do a=$(timeout 10 resolvectl query --cache=no --legend=no -t A example.com 2>/dev/null); case "$a" in *' IN A 0.0.0.0'*) ZERO=$((ZERO+1)) ;; *' IN A '*) REAL=$((REAL+1)) ;; esac; done; }
part_blocked() {
    begin blocked; allowed blocked; local ms
    for ms in 0 20 100; do
        peer delay $ms || { fail "blocked: the own server takes the delay"; continue; }
        capture blocked_50
        check "blocked $ms ms: the real address 0 times ($REAL), blocked 50 times ($ZERO)" [ "$REAL:$ZERO" = 0:50 ]
        packet_check "blocked $ms ms: nothing to 9.9.9.9 ($USUAL packets)" [ "$USUAL" = 0 ]
    done
    peer delay 0; no_drift blocked
}

part_stopped() {
    begin stopped; allowed stopped
    within 75 entry_is "$CABLE" test answered || fail "stopped 0 the test lookup is answered before"
    peer dns off || { fail "stopped: the own server can be stopped"; return; }
    if within 75 entry_is "$CABLE" test failed; then pass "stopped 1 nizhod says so after $TOOK s"; else fail "stopped 1 nizhod says so within 75 s"; fi
    info "open Settings, Privacy, DNS now if you want a picture of the sentence"
    capture made_up 5
    check "stopped 2 no name resolves ($ANSWERS)" [ "$ANSWERS" = 0 ]
    packet_check "stopped 3 nothing to 9.9.9.9 ($USUAL packets)" [ "$USUAL" = 0 ]
    packet_check "stopped 4 the capture shows the questions to $PEER ($OWN)" [ "$OWN" -gt 0 ]
    peer dns on
    if within 75 entry_is "$CABLE" test answered; then pass "stopped 5 answered again after $TOOK s"; else fail "stopped 5 answered again within 75 s"; fi
    no_drift stopped
}

go_other()   { nmcli connection up "$OTHER" >/dev/null 2>&1; within 100 usual; BACK=$TOOK; }
part_move() {
    begin move; allowed move
    nmcli connection delete "$OTHER" >/dev/null 2>&1
    nmcli connection add type ethernet ifname "$CABLE" con-name "$OTHER" autoconnect no >/dev/null
    go_other; if usual; then pass "move 1 Encrypted, and names go to the usual server, $BACK s after the connection came up"; else fail "move 1 the usual state on the other network" "status $(status)"; fi
    check "move 2 within 10 s ($BACK)" [ "$BACK" -le 10 ]
    capture made_up 5
    packet_check "move 3 no question on port 53 ($PLAIN)" [ "$PLAIN" = 0 ]
    packet_check "move 4 the usual server is asked ($USUAL packets)" [ "$USUAL" -gt 0 ]
    check "move 5 the entry of that network says nothing was chosen ($(entry "$CABLE" chosen))" entry_is "$CABLE" chosen no
    nmcli connection up uuid "$CABLE_UUID" >/dev/null 2>&1
    if within 100 only_own && [ "$TOOK" -le 10 ]; then pass "move 6 back on the allowed network: only its own server after $TOOK s"; else fail "move 6 back on the allowed network within 10 s ($TOOK)"; fi
    capture made_up 10
    packet_check "move 7 nothing to 9.9.9.9 ($USUAL packets), 10 names at $PEER ($(names_asked))" [ "$USUAL:$(names_asked)" = 0:10 ]
    no_drift move
}

part_two() {
    local gw; gw=$(ip -4 route show default dev "$CABLE" | sed -n 's/.* via \([^ ]*\).*/\1/p' | head -1)
    begin two; allowed two
    command -v dnsmasq >/dev/null || { skip "two: dnsmasq is not installed"; return; }
    # The cable carries the traffic: its way out comes first.
    second_up || { second_gone; skip "two: the second network could not be made"; return; }
    if within 100 entry_is "$CABLE" decides yes; then pass "two 1 nizhod says that the cable carries the traffic, after $TOOK s"; else fail "two 1 nizhod says that the cable carries the traffic ($(entry "$CABLE" decides))"; fi
    within 15 only_own; capture made_up 10
    packet_check "two 2 nothing to 9.9.9.9 ($USUAL packets), 10 names at $PEER ($(names_asked))" [ "$USUAL:$(names_asked)" = 0:10 ]
    # Now the second one does. It leads nowhere, so the usual server and the script's own packets
    # keep their way over the cable.
    if [ -z "$gw" ] || ! nmcli device modify "$CABLE" +ipv4.routes "9.9.9.9/32 $gw" +ipv4.routes "$MARK/32 $gw" >/dev/null 2>&1; then
        skip "two 3 to 6: no gateway on the cable"; second_gone; return
    fi
    nmcli connection modify "$SECOND" ipv4.route-metric 50 && nmcli connection up "$SECOND" >/dev/null 2>&1
    # shellcheck disable=SC2317  # called by name, through "within"
    second_decides() { entry_is "$CABLE" decides no && entry_is "$CABLE" here_own '' && global_all; }
    if within 100 second_decides; then pass "two 3 the second one carries the traffic and the usual server is asked, after $TOOK s ($(status))"; else fail "two 3 the usual server is asked (decides $(entry "$CABLE" decides), at the own server: $(entry "$CABLE" here_own), $(status))"; fi
    capture made_up 10
    packet_check "two 4 nothing to the own server ($OWN packets), the usual one is asked ($USUAL packets)" [ "$OWN:$((USUAL > 0))" = 0:1 ]
    # Back to the cable, with the second one still there.
    nmcli connection modify "$SECOND" ipv4.route-metric 5000 && nmcli connection up "$SECOND" >/dev/null 2>&1
    if within 100 only_own; then pass "two 5 the cable carries the traffic again: only the own server, after $TOOK s"; else fail "two 5 only the own server again (decides $(entry "$CABLE" decides), $(status))"; fi
    capture made_up 10
    packet_check "two 6 nothing to 9.9.9.9 ($USUAL packets), 10 names at $PEER ($(names_asked))" [ "$USUAL:$(names_asked)" = 0:10 ]
    second_gone
    if within 100 only_own; then pass "two 7 that network is gone: only the own server, after $TOOK s"; else fail "two 7 only the own server" "status $(status)"; fi
    nmcli connection up uuid "$CABLE_UUID" >/dev/null 2>&1; no_drift two
}

part_split() {
    begin split; allowed split
    if within 75 entry_is "$CABLE" alone yes; then pass "split 1 without a VPN nizhod says that no other server is asked"; else fail "split 1 without a VPN nizhod says that no other server is asked ($(entry "$CABLE" alone))"; fi
    nmcli connection add type wireguard ifname "$SPLIT" con-name "$SPLIT" autoconnect no wireguard.private-key "$(head -c 32 /dev/urandom | base64)" \
        ipv4.method manual ipv4.addresses 10.98.0.2/32 ipv4.dns 10.98.0.1 ipv4.dns-search work.example ipv6.method disabled >/dev/null
    nmcli connection up "$SPLIT" >/dev/null 2>&1 || { skip "split: the VPN could not be made"; return; }
    if within 75 entry_is "$CABLE" alone no; then pass "split 2 with a VPN for its own domain it no longer says so, after $TOOK s"; else fail "split 2 with a VPN for its own domain it no longer says so" "$(resolvectl status "$SPLIT" | tr -s ' ' | tr '\n' ';')"; fi
    check "split 3 the network's own server is still asked and the usual one is not ($(entry "$CABLE" in_use))" [ "$(entry "$CABLE" own):$(entry "$CABLE" usual)" = "$PEER:no" ]
    nmcli connection delete "$SPLIT" >/dev/null 2>&1
    local seen; seen=$(runuser -u nobody -- busctl get-property org.nizho.nizhod /org/nizho/nizhod org.nizho.nizhod Settings 2>/dev/null)
    check "split 4 an ordinary account can read the entries" [ -n "$seen" ]
    case "$seen" in *"$CABLE_UUID"*) fail "split 5 they do not hold the network's UUID" ;; *) pass "split 5 they do not hold the network's UUID" ;; esac
    no_drift split
}

part_vpn() {
    begin vpn; typed_in default; within 100 only_own || fail "vpn 0 the typed server is the only one asked first ($(status))"
    nmcli connection add type wireguard ifname "$SPLIT" con-name "$SPLIT" autoconnect no wireguard.private-key "$(head -c 32 /dev/urandom | base64)" \
        ipv4.method manual ipv4.addresses 10.98.0.2/32 ipv4.dns 10.98.0.1 ipv4.dns-search '~.' ipv6.method disabled >/dev/null
    nmcli connection up "$SPLIT" >/dev/null 2>&1 || { skip "vpn: the VPN could not be made"; return; }
    if within 75 is_status VpnDns && [ "$TOOK" -le 10 ]; then pass "vpn 1 nizhod follows the VPN after $TOOK s"; else fail "vpn 1 nizhod follows the VPN within 10 s ($TOOK s)" "status $(status)"; fi
    # The VPN has no other end: no name resolves, and none may be asked for on the cable instead.
    capture made_up 5
    packet_check "vpn 2 nothing to $PEER ($OWN), to 9.9.9.9 ($USUAL) or to any port 53 ($PLAIN) on the cable" [ "$OWN:$USUAL:$PLAIN" = 0:0:0 ]
    nmcli connection delete "$SPLIT" >/dev/null 2>&1
    if within 100 only_own && [ "$TOOK" -le 10 ]; then pass "vpn 3 the typed server is back $TOOK s after the VPN"; else fail "vpn 3 the typed server is back within 10 s ($TOOK s)" "status $(status)"; fi
    capture made_up 10
    packet_check "vpn 4 nothing to 9.9.9.9 ($USUAL packets), 10 names at $PEER ($(names_asked))" [ "$USUAL:$(names_asked)" = 0:10 ]
    no_drift vpn
}

part_restarts() {
    begin restarts; allowed restarts
    systemctl restart nizhod; sleep 5
    within 100 only_own; check "restarts 1 nizhod: still only the own server ($(status), after $TOOK s)" only_own
    capture made_up 10
    packet_check "restarts 2 nothing to 9.9.9.9 ($USUAL packets), 10 names at $PEER ($(names_asked))" [ "$USUAL:$(names_asked)" = 0:10 ]
    nmcli general reload; sleep 3
    capture made_up 10
    packet_check "restarts 3 after NetworkManager read its settings again: nothing to 9.9.9.9 ($USUAL), 10 names ($(names_asked))" [ "$USUAL:$(names_asked)" = 0:10 ]
    systemctl restart systemd-resolved; sleep 3
    capture made_up 10
    packet_check "restarts 4 after the resolver restarted: nothing to 9.9.9.9 ($USUAL), 10 names ($(names_asked))" [ "$USUAL:$(names_asked)" = 0:10 ]
    # Many requests at once: nizhod answers them and is not kept busy.
    local cpu0 cpu1 _; cpu0=$(systemctl show -p CPUUsageNSec --value nizhod)
    for _ in $(seq 200); do busctl call org.nizho.nizhod /org/nizho/nizhod org.nizho.nizhod Recheck >/dev/null 2>&1; done
    sleep 5; cpu1=$(systemctl show -p CPUUsageNSec --value nizhod)
    info "restarts 5 200 rechecks asked for in a row cost nizhod $(((cpu1-cpu0)/1000000)) ms of processor time"
    if runuser -u nobody -- busctl call org.nizho.nizhod /org/nizho/nizhod org.nizho.nizhod Recheck >/dev/null 2>&1; then fail "restarts 6 an ordinary account may not ask for it"; else pass "restarts 6 an ordinary account may not ask for it"; fi
}

part_reboot_before() {
    begin reboot-before; allowed reboot-before; KEEP=1
    say "Now restart the VM and run:  sudo bash $0 reboot-after"
}
part_reboot_after() {
    begin reboot-after; [ -e "$SAVED" ] || { skip "reboot-after: run reboot-before first"; return; }
    if within 100 only_own; then pass "reboot-after 1 only the own server (up for $(cut -d. -f1 /proc/uptime) s)"; else fail "reboot-after 1 only the own server" "status $(status)"; fi
    capture made_up 10
    packet_check "reboot-after 2 nothing to 9.9.9.9 ($USUAL packets), 10 names at $PEER ($(names_asked))" [ "$USUAL:$(names_asked)" = 0:10 ]
    if journalctl -b -q --no-pager 2>/dev/null | grep -i 'avc:  denied' | grep -qi 'busctl\|NetworkManager_dispatcher.*nizhod'; then
        fail "reboot-after 3 SELinux lets the dispatcher's script talk to nizhod" "$(journalctl -b -q --no-pager | grep -i 'avc:  denied' | grep -i 'busctl\|dispatcher' | head -3)"
    else pass "reboot-after 3 no SELinux refusal for the dispatcher's script"; fi
}

peer dns on || { say "nothing answers at $PEER_CTL: start the second computer on the host first"; exit 2; }
save_cable || { say "the cable has no saved connection"; exit 2; }
info "the cable: $CABLE, its servers now: $(link_dns)"
for part in "$@"; do
    case "$part" in
        typed|own|blocked|stopped|move|two|split|vpn|restarts) "part_$part" ;;
        reboot-before) part_reboot_before ;;
        reboot-after) part_reboot_after ;;
        *) say "unknown part: $part"; exit 2 ;;
    esac
done
if [ -z "$KEEP" ]; then
    restore_cable
    say ""; if within 100 usual; then pass "at the end: Encrypted and the usual server"; else fail "at the end: Encrypted and the usual server" "status $(status)"; fi
fi
say ""; say "PASS $PASSN  FAIL $FAILN  SKIP $SKIPN"
[ "$FAILN" = 0 ] && [ "$SKIPN" = 0 ]
