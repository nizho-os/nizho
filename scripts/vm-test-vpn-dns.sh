#!/usr/bin/env bash
# Run INSIDE a booted Nizho test VM, as root:
#     sudo bash vm-test-vpn-dns.sh [-u USER] [PART ...]
#
# NEVER run this on a real computer: it adds WireGuard connections whose DNS server does not
# exist, so for some minutes no website name can be looked up; one part changes the cable
# connection's DNS settings (and puts them back), two restart nizhod, one adds a file to
# /etc/systemd/resolved.conf.d (and removes it).
#
# What it checks (audit row C4a, 23 Dec, and the review of the fix): when a VPN brings its own
# DNS server and the domain "~.", the RUNNING systemd-resolved must stop sending names to the
# usual server. The VPN's server here (10.99.0.1) is dead, so names must stop resolving while
# a VPN is up and come back after it ends; a packet capture on the cable shows that nobody else
# was asked.
#
# Parts, each can be started on its own by name; without a name all of them run except the
# two reboot ones (about 15 minutes):
#   basic     the audit's VPN (dns-priority -50). nizhod is left to notice by itself (60 s),
#             the first seconds, DNS over TLS per device, nothing done at every check   4 min
#   default   a VPN without dns-priority: the cable keeps its server; packet capture    1.5 min
#   several   a second VPN, a name with ":", a device that is deleted                   1.5 min
#   unused    the device stays but is down; a permanent TUN device nobody serves        2 min
#   allowed   a cable connection allowed unencrypted DNS, then the VPN: only its
#             server is asked, and the network's again afterwards                       2.5 min
#   nizhod    nizhod restarted with the VPN on                                          1 min
#   oldfile   the VPN file of the version before (no Domains= line), with and without   1.5 min
#   ownfile   a person's own file with a global search domain                           1 min
#   user      -u USER (signed in at the VM's screen, not an administrator) turns a VPN
#             of their own on and off ten times                                         1.5 min
#   reboot-before / reboot-after   audit row C4f: run the first, restart the VM, run the second
#
# Take a snapshot of the VM first: a run that is killed (kill -9) cleans nothing up, and the
# cable can then stay on "unencrypted DNS allowed". Run reboot-before last: it leaves its VPN
# on, and no name resolves until reboot-after has run.
#
# Each check prints PASS, FAIL, SKIP or INFO; the exit code is non-zero if a check failed or was
# skipped. Parts other than "basic" ask nizhod to check at once (EnforceAll as root) so that
# they do not wait a minute each time. Everything made here is removed on exit: connections
# in files named nzh-vpn-*, the devices wg7 wg8 wg9 tun9, the file 10-nzh-test.conf.
#
# Each packet capture also holds two UDP packets the script sends to 192.0.2.53 port 9 (an
# address reserved for examples), before and after the lookups. A capture without both proves
# nothing and its checks fail. TCPDUMP=/path names another tcpdump binary.

set -u
CONF=/etc/systemd/resolved.conf.d/99-nizhod-dot.conf
OWN=/etc/systemd/resolved.conf.d/10-nzh-test.conf
NMDIR=/etc/NetworkManager/system-connections
LOG=/var/log/nizho/privacy.jsonl
A_NAME='nzh: vpn'; A_IF=wg9          # with ":" in the name, dns-priority -50 (the audit's)
B_NAME='nzh vpn 2'; B_IF=wg8         # dns-priority -50
D_NAME='nzh vpn default'; D_IF=wg9   # no dns-priority line
U_NAME='nzh vpn user'; U_IF=wg7
DEAD=10.99.0.1
MARK=192.0.2.53
TCPDUMP=${TCPDUMP:-tcpdump}
CAP=/run/nzh-vpn-cap.txt
PASSN=0; FAILN=0; SKIPN=0
WHO=
if [ "${1:-}" = -u ]; then WHO=${2:-}; shift 2; fi
[ $# -gt 0 ] || set -- basic default several unused allowed nizhod oldfile ownfile user

say()  { printf '%s\n' "$*"; }
pass() { PASSN=$((PASSN+1)); say "PASS  $1"; shift; for l in "$@"; do say "        $l"; done; }
fail() { FAILN=$((FAILN+1)); say "FAIL  $1"; shift; for l in "$@"; do say "        $l"; done; }
skip() { SKIPN=$((SKIPN+1)); say "SKIP  $1"; shift; for l in "$@"; do say "        $l"; done; }
info() { say "INFO  $1"; shift; for l in "$@"; do say "        $l"; done; }
head_() { say ""; say "== $* =="; }
check() { local what=$1; shift; if "$@"; then pass "$what"; else fail "$what"; fi; }

[ "$(id -u)" = 0 ] || { say "run as root inside the test VM"; exit 2; }
systemd-detect-virt --vm -q || { say "this is not a virtual machine; refusing to run"; exit 2; }
for tool in nmcli resolvectl busctl ip base64 journalctl; do command -v $tool >/dev/null || { say "missing: $tool"; exit 2; }; done
systemctl is-active -q nizhod || { say "nizhod is not running"; exit 2; }
CABLE=$(ip -4 route show default | sed -n 's/.* dev \([^ ]*\).*/\1/p' | head -1)
[ -n "$CABLE" ] || { say "no default route: the VM needs a network"; exit 2; }
CABLE_UUID=$(nmcli -g GENERAL.CON-UUID device show "$CABLE" 2>/dev/null)

status()      { busctl get-property org.nizho.nizhod /org/nizho/nizhod org.nizho.nizhod DnsStatus 2>/dev/null | cut -d'"' -f2; }
poke()        { busctl call org.nizho.nizhod /org/nizho/nizhod org.nizho.nizhod EnforceAll >/dev/null 2>&1; return 0; }
global_dom()  { resolvectl domain 2>/dev/null | sed -n 's/^Global: *//p'; }
global_has()  { global_dom | tr ' ' '\n' | grep -qxF -- "$1"; }
global_all()  { global_has '~.'; }
no_global_all() { ! global_all; }
resolved_pid() { systemctl show -p MainPID --value systemd-resolved; }
link_dns()    { resolvectl dns "$1" 2>/dev/null | sed 's/^[^:]*: *//'; }
tls_of()      { if [ "$1" = Global ]; then resolvectl status 2>/dev/null | sed -n '/^Global/,/^$/p'; else resolvectl status "$1" 2>/dev/null; fi | grep -o '[+-]DNSOverTLS' | head -1; }
tls_three()   { [ "$(tls_of Global)$(tls_of "$CABLE")$(tls_of "$1")" = "+DNSOverTLS+DNSOverTLS-DNSOverTLS" ]; }
link_lines()  { resolvectl status "$1" 2>&1 | grep -E 'Current Scopes|DNS Servers|DNS Domain' | tr -s ' ' | tr '\n' ';'; }
# A name is asked once, never from the cache. Each call takes the next name of the list.
NAMES=(kernel.org gnu.org debian.org fedoraproject.org voidlinux.org archlinux.org mozilla.org wikipedia.org python.org rust-lang.org sqlite.org openbsd.org)
NEXT=0; LOOKUP_SECS=15
lookup()      { local n=${NAMES[$((NEXT % ${#NAMES[@]}))]}; NEXT=$((NEXT+1)); LAST=$(timeout "$LOOKUP_SECS" resolvectl query --cache=no --legend=no -t A "$n" 2>&1 | head -1); printf '%s' "$LAST" | grep -q ' IN A '; }
no_lookup()   { ! lookup; }
events()      { tail -n +"$((LOG_START+1))" "$LOG" 2>/dev/null | grep '"cat":"dns"'; }
count_ev()    { events | grep -c "\"ev\":\"$1\""; }
has_ev()      { events | grep "\"ev\":\"$1\"" | grep -q -- "$2"; }
dev_ev()      { has_ev "$1" "\"$2\\\\\""; }        # the event names this device
# Reloads since the part began, by count and not by time: a VM's clock can be hours ahead in the
# first seconds of a start, and "--since" then also finds the reloads of earlier starts.
all_reloads() { journalctl --sync 2>/dev/null; journalctl -b -u systemd-resolved --no-pager -q 2>/dev/null | grep -c 'Config file reloaded'; }
reloads()     { echo $(($(all_reloads) - RELOADS0)); }
# The saved choice of a connection: encryption and search domains. Some versions of nmcli write "0 (no)", some "0".
saved_choice() { nmcli -g connection.dns-over-tls,ipv4.dns-search connection show uuid "$1" | sed 's/ (.*//' | tr '\n' ' '; }
# Waits up to 100 seconds (one check of nizhod and some room) for a command to succeed.
wait_for()    { local _; for _ in $(seq 50); do "$@" && return 0; sleep 2; done; return 1; }
cable_all()   { resolvectl domain "$CABLE" 2>/dev/null | grep -qF '~.'; }
cable_not_all() { ! cable_all; }
is_status()   { [ "$(status)" = "$1" ]; }
vpn_held()    { is_status VpnDns && no_global_all; }
vpn_held_one_reload() { vpn_held && [ "$(reloads)" = 1 ]; }
usual_back()  { is_status Encrypted && global_all; }
own_and_all() { global_has corp.test && global_all; }
same_pid()    { [ "$(resolved_pid)" = "$PID0" ]; }
# Asks nizhod to check now, then waits for the condition.
settle()      { poke; wait_for "$@"; }

mk() {  # name, device, file name, last number of the address, "prio" for dns-priority -50, [user]
    local key peer prio='' perm=''
    key=$(head -c32 /dev/urandom | base64); peer=$(head -c32 /dev/urandom | base64)
    [ "${5:-}" = prio ] && prio='dns-priority=-50\n'
    [ -n "${6:-}" ] && perm="permissions=user:$6:;\n"
    printf '[connection]\nid=%s\ntype=wireguard\ninterface-name=%s\nautoconnect=false\n%b[wireguard]\nprivate-key=%s\n[wireguard-peer.%s]\nendpoint=192.0.2.1:51820\nallowed-ips=%s/32;\n[ipv4]\nmethod=manual\naddress1=10.99.0.%s/32\ndns=%s;\ndns-search=~.;\n%b[ipv6]\nmethod=disabled\n' \
        "$1" "$2" "$perm" "$key" "$peer" "$DEAD" "$4" "$DEAD" "$prio" > "$NMDIR/$3.nmconnection"
    chmod 600 "$NMDIR/$3.nmconnection"; nmcli connection reload
}
up()   { nmcli connection up "$1" >/dev/null 2>&1 || fail "the connection \"$1\" starts"; }
down() { nmcli connection down "$1" >/dev/null 2>&1; }
CABLE_SAVED=; CABLE_TLS=; CABLE_SEARCH=
restore_cable() {
    [ -n "$CABLE_SAVED" ] || return 0
    nmcli connection modify uuid "$CABLE_UUID" connection.dns-over-tls "$CABLE_TLS" ipv4.dns-search "$CABLE_SEARCH" >/dev/null 2>&1
    nmcli device reapply "$CABLE" >/dev/null 2>&1; CABLE_SAVED=
}
CAP_PID=; KEEP_FOR_REBOOT=
cleanup() {
    [ -n "$CAP_PID" ] && kill "$CAP_PID" "$(cat "$CAP.pid" 2>/dev/null)" 2>/dev/null
    # A run stopped inside part "oldfile" can leave nizhod stopped.
    systemctl start nizhod 2>/dev/null
    [ -n "$KEEP_FOR_REBOOT" ] && return 0
    local f
    for f in "$NMDIR"/nzh-vpn-*.nmconnection; do [ -e "$f" ] || continue; nmcli connection down "$(sed -n 's/^id=//p' "$f")" >/dev/null 2>&1; rm -f "$f"; done
    nmcli connection reload >/dev/null 2>&1
    for f in wg7 wg8 wg9 tun9; do ip link delete $f 2>/dev/null; done
    restore_cable
    if [ -e "$OWN" ]; then rm -f "$OWN"; systemctl reload systemd-resolved; fi
    rm -f "$CAP" "$CAP.pid"
}
trap cleanup EXIT

# Says why the capture proves nothing; says nothing when it is usable.
cap_why() { # file
    if ! grep -q 'listening on' "$1" 2>/dev/null; then
        if [ -s "$1" ]; then echo "tcpdump did not start: $(head -1 "$1")"
        else echo "the capture file is empty: tcpdump did not start, or SELinux kept its output out of the file"; fi
    elif [ "$(grep -c " > ${MARK//./\\.}\.9:" "$1")" -lt 2 ]; then
        echo "the capture lacks the script's two marker packets: it did not see the cable for the whole time"
    fi
}
send_mark() { { echo nzh > "/dev/udp/$MARK/9"; } 2>/dev/null; }
# A check that rests on the last capture.
packet_check() { local what=$1; shift; if [ -n "$CAP_WHY" ]; then fail "$what" "no usable capture: $CAP_WHY"; else check "$what" "$@"; fi; }

# Capture on the cable while two names are looked up. Sets TO_USUAL (packets to 9.9.9.9 port
# 853), TO_NET (packets to the network's own server, port 53 or 853), RESOLVED and CAP_WHY.
capture_lookups() {
    TO_USUAL=0; TO_NET=0; RESOLVED=0
    : > "$CAP"; rm -f "$CAP.pid"
    # SELinux does not let tcpdump write a file under /run, also not one the shell opened for it.
    # It writes into a pipe and cat, in this script's domain, writes the file.
    { "$TCPDUMP" -nn -i "$CABLE" -l "port 53 or port 853 or (udp and dst host $MARK and port 9)" 2>&1 & echo $! > "$CAP.pid"; wait; } | cat > "$CAP" &
    CAP_PID=$!
    local _; for _ in $(seq 20); do grep -q 'listening on' "$CAP" && break; sleep 0.5; done
    sleep 1; send_mark
    LOOKUP_SECS=8
    if lookup; then RESOLVED=$((RESOLVED+1)); fi
    if lookup; then RESOLVED=$((RESOLVED+1)); fi
    LOOKUP_SECS=15
    sleep 2; send_mark; sleep 1
    kill "$(cat "$CAP.pid")" 2>/dev/null; wait "$CAP_PID" 2>/dev/null; CAP_PID=
    CAP_WHY=$(cap_why "$CAP")
    TO_USUAL=$(grep -c ' > 9\.9\.9\.9\.853:' "$CAP")
    if [ -n "$NET_DNS" ]; then TO_NET=$(grep -cE " > ${NET_DNS//./\\.}\.(53|853):" "$CAP"); fi
}

# Every part starts from the usual state and counts events, reloads and restarts from here.
begin() {
    head_ "$1"
    settle usual_back || { fail "$1: the usual state before the part (status $(status); Global: $(global_dom))"; return 1; }
    RELOADS0=$(all_reloads); LOG_START=$(wc -l < "$LOG" 2>/dev/null || echo 0); PID0=$(resolved_pid)
    NET_DNS=$(link_dns "$CABLE" | awk '{print $1}' | sed 's/#.*//')
}
end_part() {  # the VPN(s) are off again
    if settle usual_back; then pass "$1 afterwards: Encrypted and ~. back"; else fail "$1 afterwards: Encrypted and ~. back" "status $(status); Global: $(global_dom)"; fi
    if wait_for lookup; then pass "$1 afterwards: names resolve" "$LAST"; else fail "$1 afterwards: names resolve" "$LAST"; fi
    check "$1 no drift event for DNS in this part ($(count_ev drift))" [ "$(count_ev drift)" = 0 ]
}

part_basic() {
    begin "basic: the audit's VPN, nizhod left to notice by itself" || return
    info "versions" "$(rpm -q systemd 2>/dev/null)" "nizhod check interval: $(grep -s check_interval_secs /etc/nizhod/nizhod.toml || echo 'default (60 s)')"
    check "basic 0a the file has Domains=~." grep -qx 'Domains=~\.' "$CONF"
    if lookup; then pass "basic 0b a name resolves" "$LAST"; else fail "basic 0b a name resolves" "$LAST" "the rest means nothing without internet access"; fi
    mk "$A_NAME" $A_IF nzh-vpn-a 2 prio; up "$A_NAME"
    # The first seconds: nizhod has not looked yet. Names may go to both servers (documented).
    if lookup; then info "basic 1 right after the start a name still resolves (both servers are asked until nizhod's next check)" "$LAST"; else info "basic 1 right after the start a name does not resolve" "$LAST"; fi
    local lost=0 ts _
    for _ in $(seq 100); do if no_global_all; then lost=$(date +%s); break; fi; sleep 1; done
    if [ "$lost" != 0 ]; then pass "basic 1a the RUNNING resolver's Global scope lost ~. ($(global_dom))"; else fail "basic 1a the RUNNING resolver's Global scope lost ~." "$(resolvectl domain | tr '\n' ';')"; fi
    check "basic 1b the file has an empty Domains= line" grep -qx 'Domains=' "$CONF"
    wait_for is_status VpnDns; check "basic 1c nizhod reports VpnDns ($(status))" is_status VpnDns
    wait_for dev_ev vpn-dns $A_IF; check "basic 1d the event log names the VPN's device" dev_ev vpn-dns $A_IF
    ts=$(events | grep '"ev":"vpn-dns"' | head -1 | sed 's/.*"ts":\([0-9]*\).*/\1/')
    # The loss is seen here up to a second late, and the log has whole seconds.
    check "basic 1e \"looked up there\" was not written before the resolver lost ~. (event ${ts:-none}, loss seen $lost)" [ "${ts:-0}" -ge "$((lost-2))" ]
    if no_lookup; then pass "basic 1f a name does not resolve: it is not sent to the usual server" "$LAST"; else fail "basic 1f a name does not resolve" "$LAST"; fi
    if no_lookup; then pass "basic 1g a second name does not resolve either" "$LAST"; else fail "basic 1g a second name does not resolve" "$LAST"; fi
    check "basic 1h no drift and no 'could not be confirmed' event ($(count_ev drift), $(count_ev vpn-dns-unconfirmed))" [ "$(count_ev drift):$(count_ev vpn-dns-unconfirmed)" = 0:0 ]
    if same_pid; then pass "basic 1i systemd-resolved was reloaded, not restarted (pid $PID0)"
    else info "basic 1i systemd-resolved was RESTARTED ($PID0 -> $(resolved_pid))" "allowed once when a reload does not drop the domain, but not expected on systemd 259: see journalctl -u nizhod"; fi
    check "basic 1j DNS over TLS: Global $(tls_of Global), $CABLE $(tls_of "$CABLE"), $A_IF $(tls_of $A_IF)" tls_three $A_IF
    say "      waiting 70 s (one more check of nizhod) ..."; sleep 70
    check "basic 1k still VpnDns and no ~. ($(status); $(global_dom))" vpn_held
    check "basic 1l one reload: nothing is done at every check ($(reloads))" [ "$(reloads)" = 1 ]
    check "basic 1m one vpn-dns event, no drift ($(count_ev vpn-dns), $(count_ev drift))" [ "$(count_ev vpn-dns):$(count_ev drift)" = 1:0 ]
    down "$A_NAME"
    if wait_for usual_back; then pass "basic 2a turned off: Encrypted and ~. back without being asked"; else fail "basic 2a turned off: Encrypted and ~. back" "status $(status); Global: $(global_dom)"; fi
    check "basic 2b the end is recorded" dev_ev vpn-dns-ended $A_IF
    check "basic 2c two reloads in all ($(reloads))" [ "$(reloads)" = 2 ]
    end_part basic
}

part_default() {
    begin "default: a VPN without dns-priority, with a packet capture" || return
    command -v tcpdump >/dev/null || { skip "default: tcpdump is not installed"; return; }
    capture_lookups
    if [ -n "$CAP_WHY" ]; then fail "default 0 before the VPN the capture shows the usual server" "no usable capture: $CAP_WHY"
    elif [ "$TO_USUAL" -gt 0 ]; then pass "default 0 before the VPN the capture shows the usual server ($TO_USUAL packets to 9.9.9.9 port 853)"
    else fail "default 0 before the VPN the capture shows the usual server" "without this the captures below prove nothing"; fi
    mk "$D_NAME" $D_IF nzh-vpn-d 2; up "$D_NAME"
    settle vpn_held; check "default 1a VpnDns and no ~. ($(status); $(global_dom))" vpn_held
    # NetworkManager decides this, not Nizho: seen to take the cable's server out of the resolver.
    if [ -n "$(link_dns "$CABLE")" ]; then pass "default 1b the cable still has its own DNS server ($(link_dns "$CABLE"))"
    else skip "default 1b the cable keeps its own DNS server beside the VPN: it has none here (on 24 December NetworkManager had removed it), so this case was not tested"; fi
    capture_lookups
    check "default 1c no name resolves ($RESOLVED of 2)" [ "$RESOLVED" = 0 ]
    packet_check "default 1d nothing to 9.9.9.9 port 853 ($TO_USUAL packets)" [ "$TO_USUAL" = 0 ]
    if [ -z "$NET_DNS" ]; then fail "default 1e the network's own server is not known"
    else packet_check "default 1e nothing to the network's server $NET_DNS port 53 or 853 ($TO_NET packets)" [ "$TO_NET" = 0 ]; fi
    check "default 1f DNS over TLS: Global $(tls_of Global), $CABLE $(tls_of "$CABLE"), $D_IF $(tls_of $D_IF)" tls_three $D_IF
    check "default 1g not restarted" same_pid
    down "$D_NAME"; end_part default
}

part_several() {
    begin "several: a second VPN, a name with ':', a device that is deleted" || return
    mk "$A_NAME" $A_IF nzh-vpn-a 2 prio; mk "$B_NAME" $B_IF nzh-vpn-b 3 prio
    up "$A_NAME"; settle vpn_held; check "several 1 the first is on: VpnDns ($(status))" vpn_held
    up "$B_NAME"; settle dev_ev vpn-dns $B_IF; check "several 2a the event log names the second device" dev_ev vpn-dns $B_IF
    check "several 2b still VpnDns, no ~., one reload ($(status); $(global_dom); $(reloads))" vpn_held_one_reload
    down "$A_NAME"; settle dev_ev vpn-dns-ended $A_IF; check "several 3a the end of the first is recorded" dev_ev vpn-dns-ended $A_IF
    check "several 3b still VpnDns, no ~., one reload ($(status); $(global_dom); $(reloads))" vpn_held_one_reload
    if no_lookup; then pass "several 3c a name does not resolve" "$LAST"; else fail "several 3c a name does not resolve" "$LAST"; fi
    ip link delete $B_IF
    if settle usual_back; then pass "several 4a the device was deleted: Encrypted and ~. back"; else fail "several 4a the device was deleted: Encrypted and ~. back" "status $(status); Global: $(global_dom)"; fi
    check "several 4b the end of the second is recorded" dev_ev vpn-dns-ended $B_IF
    check "several 4c two starts, two ends, not restarted ($(count_ev vpn-dns), $(count_ev vpn-dns-ended))" [ "$(count_ev vpn-dns):$(count_ev vpn-dns-ended):$(resolved_pid)" = "2:2:$PID0" ]
    end_part several
}

part_unused() {
    begin "unused: the device stays, the link is gone" || return
    mk "$A_NAME" $A_IF nzh-vpn-a 2 prio; up "$A_NAME"
    settle vpn_held; check "unused 1 VpnDns ($(status))" vpn_held
    ip link set $A_IF down
    info "unused 2 after 'ip link set $A_IF down'" "$(link_lines $A_IF)"
    if settle usual_back; then pass "unused 2a Encrypted and ~. back within 100 s"; else fail "unused 2a Encrypted and ~. back within 100 s" "status $(status); Global: $(global_dom); $(link_lines $A_IF)"; fi
    check "unused 2b the end is recorded" dev_ev vpn-dns-ended $A_IF
    if wait_for lookup; then pass "unused 2c names resolve" "$LAST"; else fail "unused 2c names resolve" "$LAST"; fi
    down "$A_NAME"; ip link delete $A_IF 2>/dev/null
    # A TUN device that stays although no program serves it: it has no carrier.
    local before; before=$(count_ev vpn-dns)
    ip tuntap add dev tun9 mode tun && ip link set tun9 up && ip addr add 10.98.0.2/32 dev tun9
    resolvectl dns tun9 $DEAD; resolvectl domain tun9 '~.'
    info "unused 3 a TUN device with a DNS server and ~. and no program" "$(link_lines tun9)"
    poke; sleep 5; poke; sleep 3
    check "unused 3a still Encrypted with ~. ($(status); $(global_dom))" usual_back
    check "unused 3b no VPN event for it ($(count_ev vpn-dns), before: $before)" [ "$(count_ev vpn-dns)" = "$before" ]
    if lookup; then pass "unused 3c names resolve" "$LAST"; else fail "unused 3c names resolve" "$LAST"; fi
    ip link delete tun9
    check "unused 4 not restarted" same_pid
    end_part unused
}

part_allowed() {
    begin "allowed: a network allowed unencrypted DNS, then the VPN" || return
    command -v tcpdump >/dev/null || { skip "allowed: tcpdump is not installed"; return; }
    if [ -z "$CABLE_UUID" ] || [ -z "$NET_DNS" ]; then skip "allowed: the cable has no saved connection or no DNS server of its own"; return; fi
    CABLE_TLS=$(nmcli -g connection.dns-over-tls connection show uuid "$CABLE_UUID" | awk '{print $1}')
    CABLE_SEARCH=$(nmcli -g ipv4.dns-search connection show uuid "$CABLE_UUID"); CABLE_SAVED=1
    # What the dashboard's "Allow on this network only" sets.
    nmcli connection modify uuid "$CABLE_UUID" connection.dns-over-tls no ipv4.dns-search '~.' && nmcli device reapply "$CABLE" >/dev/null
    settle is_status ForcedPlaintext; check "allowed 0 the cable is allowed unencrypted DNS ($(status))" is_status ForcedPlaintext
    # The network drops for a moment while nizhod checks: as long as the resolver still lists
    # the network's server, the answer must not be "Encrypted".
    local seen lines
    ip link set "$CABLE" down; sleep 1; poke; sleep 3; seen=$(status); lines=$(link_lines "$CABLE")
    ip link set "$CABLE" up; sleep 2; nmcli device connect "$CABLE" >/dev/null 2>&1
    case "$lines" in
        *"DNS Servers: "[0-9a-f]*)
            if [ "$seen" != Encrypted ]; then pass "allowed 0b with the cable's link down nizhod does not say Encrypted ($seen)" "$lines"
            else fail "allowed 0b with the cable's link down nizhod does not say Encrypted" "$lines"; fi ;;
        *) info "allowed 0b with the link down the resolver lists no server for the cable, so there is nothing to judge (status $seen)" "$lines" ;;
    esac
    settle is_status ForcedPlaintext; check "allowed 0c the cable is back and allowed unencrypted DNS ($(status))" is_status ForcedPlaintext
    mk "$D_NAME" $D_IF nzh-vpn-d 2; up "$D_NAME"
    settle dev_ev vpn-dns $D_IF; check "allowed 1a the VPN is recorded" dev_ev vpn-dns $D_IF
    # The network's own server is not to be asked beside the VPN's: nizhod takes "~." off the running
    # connection. The saved one stays, and the choice comes back when the VPN ends.
    settle is_status VpnDns; check "allowed 1b the state is the VPN's DNS ($(status))" is_status VpnDns
    check "allowed 1c the cable is no longer asked for every name ($(link_lines "$CABLE"))" cable_not_all
    check "allowed 1c' the saved choice is still there" [ "$(saved_choice "$CABLE_UUID")" = "0 ~. " ]
    check "allowed 1d the running resolver's Global scope has no ~. ($(global_dom))" no_global_all
    capture_lookups
    packet_check "allowed 1e nothing to the network's server $NET_DNS ($TO_NET packets)" [ "$TO_NET" = 0 ]
    packet_check "allowed 1f nothing to 9.9.9.9 port 853 ($TO_USUAL packets)" [ "$TO_USUAL" = 0 ]
    down "$D_NAME"; settle dev_ev vpn-dns-ended $D_IF; check "allowed 2 the end is recorded" dev_ev vpn-dns-ended $D_IF
    settle is_status ForcedPlaintext; check "allowed 2b the network's own server is back ($(status))" is_status ForcedPlaintext
    check "allowed 2c the cable is asked for every name again ($(link_lines "$CABLE"))" cable_all
    capture_lookups
    packet_check "allowed 2d questions to $NET_DNS ($TO_NET packets), none to 9.9.9.9 port 853 ($TO_USUAL)" [ "$TO_NET" -gt 0 -a "$TO_USUAL" = 0 ]
    restore_cable
    end_part allowed
}

part_nizhod() {
    begin "nizhod: restarted with the VPN on" || return
    mk "$A_NAME" $A_IF nzh-vpn-a 2 prio; up "$A_NAME"
    settle vpn_held; check "nizhod 1 VpnDns ($(status))" vpn_held
    systemctl restart nizhod
    wait_for is_status VpnDns; check "nizhod 2a still VpnDns and no ~. after the restart ($(status); $(global_dom))" vpn_held
    check "nizhod 2b the VPN is recorded once more, with no end in between ($(count_ev vpn-dns), $(count_ev vpn-dns-ended))" [ "$(count_ev vpn-dns):$(count_ev vpn-dns-ended)" = 2:0 ]
    check "nizhod 2c systemd-resolved was not restarted and was reloaded once ($(reloads))" [ "$(resolved_pid):$(reloads)" = "$PID0:1" ]
    if no_lookup; then pass "nizhod 2d a name does not resolve" "$LAST"; else fail "nizhod 2d a name does not resolve" "$LAST"; fi
    down "$A_NAME"; end_part nizhod
}

part_oldfile() {
    begin "oldfile: the VPN file of the version before" || return
    local old; old=$(grep -v '^Domains=' "$CONF")
    mk "$A_NAME" $A_IF nzh-vpn-a 2 prio; up "$A_NAME"
    settle vpn_held; check "oldfile 1 VpnDns ($(status))" vpn_held
    systemctl stop nizhod; printf '%s\n' "$old" > "$CONF"; systemctl start nizhod
    wait_for vpn_held; check "oldfile 2a with the VPN on: VpnDns and no ~. ($(status); $(global_dom))" vpn_held
    check "oldfile 2b the file has the empty Domains= line again" grep -qx 'Domains=' "$CONF"
    if no_lookup; then pass "oldfile 2c a name does not resolve" "$LAST"; else fail "oldfile 2c a name does not resolve" "$LAST"; fi
    down "$A_NAME"; settle usual_back
    systemctl stop nizhod; printf '%s\n' "$old" > "$CONF"; systemctl start nizhod
    if wait_for usual_back; then pass "oldfile 3a without a VPN: Encrypted and ~."; else fail "oldfile 3a without a VPN: Encrypted and ~." "status $(status); Global: $(global_dom)"; fi
    check "oldfile 3b the file has Domains=~." grep -qx 'Domains=~\.' "$CONF"
    if same_pid; then info "oldfile 4 systemd-resolved was not restarted"; else info "oldfile 4 systemd-resolved was restarted ($PID0 -> $(resolved_pid)): expected here, the old file is rewritten as a foreign one"; fi
    if wait_for lookup; then pass "oldfile 5 names resolve" "$LAST"; else fail "oldfile 5 names resolve" "$LAST"; fi
}

part_ownfile() {
    begin "ownfile: a person's own global search domain" || return
    printf '[Resolve]\nDomains=corp.test\n' > "$OWN"; systemctl reload systemd-resolved
    check "ownfile 0 the Global scope has corp.test and ~. ($(global_dom))" own_and_all
    mk "$A_NAME" $A_IF nzh-vpn-a 2 prio; up "$A_NAME"
    settle vpn_held; check "ownfile 1a VpnDns and no ~. ($(status); $(global_dom))" vpn_held
    if global_has corp.test; then fail "ownfile 1b corp.test is cleared while the VPN is on, as documented ($(global_dom))"; else pass "ownfile 1b corp.test is cleared while the VPN is on, as documented"; fi
    down "$A_NAME"; settle usual_back
    check "ownfile 2 corp.test and ~. are back ($(global_dom))" own_and_all
    rm -f "$OWN"; systemctl reload systemd-resolved
    end_part ownfile
}

as_user() { systemd-run -q --wait --pipe --collect --user -M "$WHO@" "$@" 2>&1; }
part_user() {
    begin "user: an ordinary account turns a VPN of its own on and off ten times" || return
    if [ -z "$WHO" ] || ! id "$WHO" >/dev/null 2>&1; then skip "user: start with -u USER (an account signed in at the VM's screen, not an administrator)"; return; fi
    local ok=0 _
    mk "$U_NAME" $U_IF nzh-vpn-u 4 "" "$WHO"
    if ! as_user nmcli connection up "$U_NAME" >/dev/null; then skip "user: $WHO could not start the connection; is the account signed in at the screen?" "$(as_user nmcli connection up "$U_NAME" | tail -1)"; return; fi
    settle vpn_held; check "user 1 the account's own VPN is followed: VpnDns ($(status))" vpn_held
    as_user nmcli connection down "$U_NAME" >/dev/null
    for _ in $(seq 10); do
        if as_user nmcli connection up "$U_NAME" >/dev/null; then ok=$((ok+1)); fi
        poke; sleep 3
        as_user nmcli connection down "$U_NAME" >/dev/null; poke; sleep 3
    done
    check "user 2 ten starts worked ($ok)" [ "$ok" = 10 ]
    check "user 3 systemd-resolved was not restarted (reloads: $(reloads))" same_pid
    check "user 4 never 'could not be confirmed' ($(count_ev vpn-dns-unconfirmed))" [ "$(count_ev vpn-dns-unconfirmed)" = 0 ]
    end_part user
}

part_reboot_before() {
    begin "reboot-before: audit row C4f" || return
    mk "$A_NAME" $A_IF nzh-vpn-a 2 prio
    sed -i 's/^autoconnect=false/autoconnect=true/' "$NMDIR/nzh-vpn-a.nmconnection"; nmcli connection reload; up "$A_NAME"
    settle vpn_held; check "reboot-before 1 VpnDns and no ~. ($(status); $(global_dom))" vpn_held
    check "reboot-before 2 the file has the empty Domains= line" grep -qx 'Domains=' "$CONF"
    KEEP_FOR_REBOOT=1
    say ""; say "Now restart the VM, sign in, and run:  sudo bash $0 reboot-after"
}

part_reboot_after() {
    head_ "reboot-after: audit row C4f"
    local boot; boot=$(date -d "$(uptime -s)" +%s)
    PID0=$(resolved_pid); NET_DNS=
    LOG_START=$(awk -v t="$boot" -F'"ts":' '{split($2,a,","); if (a[1] < t) n=NR} END {print n+0}' "$LOG")
    [ -e "$NMDIR/nzh-vpn-a.nmconnection" ] || { skip "reboot-after: run reboot-before first"; return; }
    wait_for vpn_held; check "reboot-after 1 after the start: VpnDns and no ~. ($(status); $(global_dom))" vpn_held
    check "reboot-after 2 the VPN is recorded since the start" dev_ev vpn-dns $A_IF
    check "reboot-after 3 no drift and no 'could not be confirmed' since the start ($(count_ev drift), $(count_ev vpn-dns-unconfirmed))" [ "$(count_ev drift):$(count_ev vpn-dns-unconfirmed)" = 0:0 ]
    if no_lookup; then pass "reboot-after 4 a name does not resolve" "$LAST"; else fail "reboot-after 4 a name does not resolve" "$LAST"; fi
    down "$A_NAME"; end_part reboot-after
}

for part in "$@"; do
    case "$part" in
        basic|default|several|unused|allowed|nizhod|oldfile|ownfile|user) "part_$part" ;;
        reboot-before) part_reboot_before ;;
        reboot-after) part_reboot_after ;;
        *) say "unknown part: $part"; exit 2 ;;
    esac
done
say ""; say "PASS $PASSN  FAIL $FAILN  SKIP $SKIPN"
[ "$FAILN" = 0 ] && [ "$SKIPN" = 0 ]
