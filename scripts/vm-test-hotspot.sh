#!/usr/bin/env bash
# Run INSIDE a booted Nizho test VM, as root:   sudo bash vm-test-hotspot.sh USER [SECOND_USER]
#
# USER is an account that is signed in at the VM's screen and is NOT an administrator.
# SECOND_USER is another account that is ALSO signed in at the screen (switch user, sign in, switch
# back). Without it the check "another account cannot read the password" is not done, and the run
# does not count for that point.
#
# NEVER run this on a real computer: it loads mac80211_hwsim (four pretend Wi-Fi cards), restarts
# NetworkManager and firewalld, and turns hotspots on and off.
#
# What it checks: "Final VM list for main" (the numbers in the headings below) in
# docs/research NIZHO-HOTSPOT-GUARDIAN-23DEC.md, and the VM section of NIZHO-HOTSPOT-PLAN-23DEC.md.
# Each check prints PASS, FAIL, SKIP or INFO with the evidence; the exit code is non-zero if a check
# failed OR was skipped. Everything it makes (three network namespaces, the pretend cards, two
# NetworkManager profiles, files named /run/nzh-*) is removed on exit, and the blocked list is put back.
#
# Not here, because they need eyes or real hardware: the code on a phone's camera, real cards, whether a
# real phone shows that it was disconnected, battery, the lid.
#
# Takes about 30 minutes: one check waits three minutes and one waits for the five-minute auto-off.
#
# First, once per boot, for the pretend cards (this writes to an overlay that a restart throws away):
#     bootc usr-overlay && dnf install -y "kernel-modules-internal-$(uname -r)" tcpdump
# SLEEP=1 in front of the command also tries sleep; rtcwake restarted a VM on 24 December instead of waking it.
#
# Learned in the run of 24 December, and why some lines look odd:
#   - "ip netns exec" runs in SELinux's ifconfig_t, which may not start wpa_supplicant: nsenter is used.
#   - Nizho's nm-shared zone refuses ping on purpose: traffic is a DNS question to this computer.
#   - pkexec needs the person's own session: systemd-run --user, not sudo -u alone.

set -u
WHO=${1:-}
SECOND=${2:-}
HELPER=/usr/libexec/nizho-hotspot-devices
LIST=/etc/nizho/hotspot-blocked
AP=wlan0
A_NS=nzh-a; A_IF=wlan1; A_IP=10.42.0.201
B_NS=nzh-b; B_IF=wlan2; B_IP=10.42.0.202
R_NS=nzh-r; R_IF=wlan3; R_IP=10.77.0.1; HOME_IP=10.77.0.2     # R plays the home router
HOME_NAME=nzh-home; HOME_PSK=nzh-home-pass-1
GW=10.42.0.1
PASSN=0; FAILN=0; SKIPN=0
START=$(date '+%m/%d/%Y %H:%M:%S')

say()  { printf '%s\n' "$*"; }
pass() { PASSN=$((PASSN+1)); say "PASS  $1"; shift; for l in "$@"; do say "        $l"; done; }
fail() { FAILN=$((FAILN+1)); say "FAIL  $1"; shift; for l in "$@"; do say "        $l"; done; }
skip() { SKIPN=$((SKIPN+1)); say "SKIP  $1"; shift; for l in "$@"; do say "        $l"; done; }
info() { say "INFO  $1"; shift; for l in "$@"; do say "        $l"; done; }
head_() { say ""; say "== $* =="; }
check() { local what=$1; shift; if "$@"; then pass "$what"; else fail "$what"; fi; }

[ "$(id -u)" = 0 ] || { say "run as root inside the test VM"; exit 2; }
[ -n "$WHO" ] && id "$WHO" >/dev/null 2>&1 || { say "usage: vm-test-hotspot.sh USER [SECOND_USER]"; exit 2; }
[ "$(getenforce 2>/dev/null)" = Enforcing ] || { say "SELinux is not enforcing: nothing here would count"; exit 2; }
systemd-detect-virt -q || { say "this is not a virtual machine; refusing to run"; exit 2; }
WHO_UID=$(id -u "$WHO")
[ -S "/run/user/$WHO_UID/bus" ] || { say "$WHO has no session bus: sign that account in at the VM's screen first"; exit 2; }
for tool in iw nft nmcli wpa_supplicant wpa_cli wpa_passphrase busctl tcpdump flock nsenter python3; do command -v $tool >/dev/null || { say "missing: $tool"; exit 2; }; done

as() { local u=$1; shift; local id_; id_=$(id -u "$u"); sudo -u "$u" env XDG_RUNTIME_DIR="/run/user/$id_" DBUS_SESSION_BUS_ADDRESS="unix:path=/run/user/$id_/bus" "$@"; }
as_user() { as "$WHO" "$@"; }
hotspot() { as_user busctl --user --timeout=45 call org.nizho.Hotspot /org/nizho/Hotspot org.nizho.Hotspot1 "$@" 2>&1; }
state()   { as_user busctl --user get-property org.nizho.Hotspot /org/nizho/Hotspot org.nizho.Hotspot1 State 2>/dev/null | cut -d'"' -f2; }
is_ap()   { iw dev $AP info 2>/dev/null | grep -q 'type AP'; }
tables()  { nft list ruleset 2>/dev/null | grep -c 'table netdev nizho_hotspot'; }
no_tables() { [ "$(tables)" = 0 ]; }
in_rules() { nft list table netdev nizho_hotspot 2>/dev/null | grep -q "$1"; }
watcher() { pgrep -f 'nizho-hotspot-devices watch' >/dev/null; }
in_ns()   { local ns=$1; shift; nsenter --net="/run/netns/$ns" -- "$@"; }
joined()  { in_ns "$1" iw dev "$2" link 2>/dev/null | grep -q '^Connected to'; }
# Traffic with this computer: any answer to a DNS question sent to it counts, also "refused".
reach()   { in_ns "$1" python3 -I -c '
import os, socket, sys
s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM); s.settimeout(1)
for _ in range(3):
    q = os.urandom(2) + b"\1\0\0\1\0\0\0\0\0\0\5nizho\4test\0\0\1\0\1"
    try:
        s.sendto(q, (sys.argv[1], 53))
        if s.recv(512)[:2] == q[:2]: sys.exit(0)
    except OSError: pass
sys.exit(1)' "$GW" >/dev/null 2>&1; }
# As the person at the screen, inside their own session: what polkit asks for.
in_session() { as_user systemd-run --user --pipe --wait --quiet --collect "$@"; }
wpa()     { wpa_cli -p /run/wpa_supplicant -s /run/wpa_supplicant -i $AP "$@" 2>&1; }
denied()  { wpa deny_acl show | grep -qi "$1"; }
rules_unit() { systemctl show -p ActiveState --value nizho-hotspot-rules.service; }
home_works() { nmcli -g GENERAL.CONNECTION device show $AP 2>/dev/null | grep -qx "$HOME_NAME" && ping -I $AP -c 2 -i 0.3 -W 1 -q $R_IP >/dev/null 2>&1; }
mac_of()  { in_ns "$1" ip -o link show dev "$2" | sed -n 's|.* link/ether \([0-9a-f:]*\) .*|\1|p'; }   # not /sys: nsenter leaves the host's
wait_for() { local n=$1; shift; while [ "$n" -gt 0 ]; do "$@" && return 0; sleep 1; n=$((n-1)); done; return 1; }
# After an ending: no rule of ours anywhere, and the ordinary Wi-Fi carries traffic again.
clean_end() { # what, seconds for the rules to go
    if wait_for "$2" no_tables; then pass "$1: no nizho_hotspot table left"; else fail "$1: rules were left behind" "$(nft list ruleset | grep -A8 nizho_hotspot | head -12)"; fi
    if wait_for 45 home_works; then pass "$1: the ordinary Wi-Fi is back and carries traffic"; else fail "$1: the ordinary Wi-Fi does not work" "$(nmcli -t -f DEVICE,STATE,CONNECTION device | grep "^$AP")"; fi
}

client_up() { # namespace card ip network password
    local ns=$1 dev=$2 addr=$3 net=$4 psk=$5
    client_down "$ns"; sleep 0.5
    wpa_passphrase "$net" "$psk" > "/run/nzh-$ns.conf"
    in_ns "$ns" wpa_supplicant -B -i"$dev" -c "/run/nzh-$ns.conf" -P "/run/nzh-$ns.pid" >/dev/null 2>&1
    in_ns "$ns" ip addr replace "$addr/24" dev "$dev"
}
client_down() { [ -f "/run/nzh-$1.pid" ] && kill "$(cat "/run/nzh-$1.pid")" 2>/dev/null; rm -f "/run/nzh-$1.pid" "/run/nzh-$1.conf"; }
set_mac() { client_down "$1"; in_ns "$1" ip link set "$2" down; in_ns "$1" ip link set "$2" address "$3"; in_ns "$1" ip link set "$2" up; }

cleanup() {
    say ""; say "== Cleaning up =="
    hotspot TurnOff >/dev/null 2>&1
    [ -n "${HOLD:-}" ] && kill "$HOLD" 2>/dev/null
    [ -n "${GAP_PID:-}" ] && kill "$GAP_PID" 2>/dev/null
    [ -n "${DUMP_PID:-}" ] && kill "$DUMP_PID" 2>/dev/null
    for ns in $A_NS $B_NS $R_NS; do client_down $ns; ip netns del $ns 2>/dev/null; done
    for c in "$HOME_NAME" "Phone Transfer" nzh-plasma-hotspot; do nmcli connection delete "$c" >/dev/null 2>&1; done
    if [ -n "${LIST_BACKUP:-}" ]; then if [ -s "$LIST_BACKUP" ]; then cp "$LIST_BACKUP" "$LIST"; else rm -f "$LIST"; fi; rm -f "$LIST_BACKUP"; fi
    "$HELPER" apply >/dev/null 2>&1
    modprobe -r mac80211_hwsim 2>/dev/null
    rm -f /run/nzh-*
    say "passed $PASSN, failed $FAILN, skipped $SKIPN"
    [ "$SKIPN" = 0 ] || say "A skipped check is not a passed one: this run does not count for those points."
}
trap cleanup EXIT
trap 'exit 130' INT TERM

head_ "Set-up: four pretend Wi-Fi cards, one of them the home router"
LIST_BACKUP=$(mktemp); [ -f "$LIST" ] && cp "$LIST" "$LIST_BACKUP"; rm -f "$LIST"
modprobe mac80211_hwsim radios=4 || { fail "mac80211_hwsim could not be loaded"; exit 1; }
wait_for 15 test -d /sys/class/net/$AP/phy80211 || { fail "no $AP after loading mac80211_hwsim"; exit 1; }
for pair in "$A_NS $A_IF" "$B_NS $B_IF" "$R_NS $R_IF"; do
    set -- $pair
    ip netns add "$1"
    iw phy "$(cat "/sys/class/net/$2/phy80211/name")" set netns name "$1" || { fail "could not move $2 into $1"; exit 1; }
    in_ns "$1" ip link set lo up; in_ns "$1" ip link set "$2" up
done
ip link set hwsim0 up 2>/dev/null && { tcpdump -U -i hwsim0 -w - 2>/dev/null > >(cat > /run/nzh-hotspot.pcap) & DUMP_PID=$!; }
MAC_A=$(mac_of $A_NS $A_IF); MAC_B=$(mac_of $B_NS $B_IF)
info "cards" "this computer $AP; device A $A_IF $MAC_A; device B $B_IF $MAC_B; home router $R_IF"
# The home router: wpa_supplicant as an access point in its own namespace, fixed addresses (no DHCP needed).
printf 'network={\n ssid="%s"\n mode=2\n frequency=2437\n key_mgmt=WPA-PSK\n proto=RSN\n pairwise=CCMP\n psk="%s"\n}\n' "$HOME_NAME" "$HOME_PSK" > /run/nzh-$R_NS.conf
in_ns $R_NS wpa_supplicant -B -i$R_IF -c /run/nzh-$R_NS.conf -P /run/nzh-$R_NS.pid >/dev/null 2>&1
in_ns $R_NS ip addr replace $R_IP/24 dev $R_IF
nmcli connection add type wifi ifname $AP con-name "$HOME_NAME" ssid "$HOME_NAME" wifi-sec.key-mgmt wpa-psk wifi-sec.psk "$HOME_PSK" \
    ipv4.method manual ipv4.addresses $HOME_IP/24 ipv6.method disabled connection.permissions "user:$WHO" >/dev/null
nmcli device wifi rescan ifname $AP >/dev/null 2>&1; sleep 4
nmcli connection up "$HOME_NAME" >/dev/null 2>&1
wait_for 40 home_works && pass "this computer is on its ordinary Wi-Fi ($HOME_NAME) with traffic" || { fail "the ordinary Wi-Fi for the test could not be set up" "$(nmcli -t -f DEVICE,STATE,CONNECTION device)"; exit 1; }

head_ "The image and wpa_supplicant with -O /run/wpa_supplicant (list 1, 2)"
grep -qx 'OTHER_ARGS="-s -O /run/wpa_supplicant"' /etc/sysconfig/wpa_supplicant && pass "/etc/sysconfig/wpa_supplicant has -s -O /run/wpa_supplicant" || fail "/etc/sysconfig/wpa_supplicant is not as built" "$(grep OTHER_ARGS /etc/sysconfig/wpa_supplicant)"
for f in /usr/libexec/nizho-hotspot-devices /usr/bin/nizho-hotspot /usr/share/polkit-1/actions/org.nizho.hotspot-devices.policy /usr/share/dbus-1/services/org.nizho.Hotspot.service /usr/sbin/iw /usr/sbin/nft; do
    [ -e "$f" ] || fail "missing in the image: $f"
done
if pgrep -a wpa_supplicant | grep -q -- '-O /run/wpa_supplicant'; then pass "wpa_supplicant runs with -O, and ordinary Wi-Fi works with it" "$(pgrep -a -x wpa_supplicant | head -1)"; else fail "wpa_supplicant runs without -O: the deny list cannot be reached" "$(pgrep -a -x wpa_supplicant | head -1)"; fi
check "/run/wpa_supplicant is closed to normal users" sh -c '! sudo -u "$0" ls /run/wpa_supplicant >/dev/null 2>&1' "$WHO"
check "its sockets are closed to normal users" sh -c '[ -z "$(find /run/wpa_supplicant -mindepth 1 -perm /007 2>/dev/null)" ]'
GROUP=$(stat -c %G /run/wpa_supplicant); [ "$GROUP" != wheel ] && pass "the folder's group is $GROUP, not wheel" || fail "the folder belongs to the group wheel: administrators could talk to wpa_supplicant"
systemctl restart wpa_supplicant
wait_for 60 home_works && pass "ordinary Wi-Fi with traffic after a restart of wpa_supplicant" || fail "no ordinary Wi-Fi after a restart of wpa_supplicant"
systemctl kill -s KILL wpa_supplicant      # the image's own; the pretend home router has another
wait_for 90 home_works && pass "ordinary Wi-Fi with traffic after kill -9 of wpa_supplicant" || fail "no ordinary Wi-Fi after kill -9 of wpa_supplicant" "$(systemctl is-active wpa_supplicant) $(journalctl -b -u wpa_supplicant --no-pager | tail -3)"

head_ "The dispatcher script (list 3)"
L=/usr/lib/NetworkManager/dispatcher.d/50-nizho-hotspot
[ "$(readlink "$L")" = no-wait.d/50-nizho-hotspot ] && [ -x "$L" ] && pass "it is linked from no-wait.d" || fail "the dispatcher script is not a link into no-wait.d" "$(ls -l "$L" 2>&1)"
PRE=$(ls /usr/lib/NetworkManager/dispatcher.d/pre-up.d /etc/NetworkManager/dispatcher.d/pre-up.d 2>/dev/null | grep -v ':$' | grep .)
[ -z "$PRE" ] && pass "no pre-up script exists that would hold a connection back" || info "pre-up scripts (they are waited for, ours is not one of them)" "$PRE"
nmcli connection down "$HOME_NAME" >/dev/null 2>&1; T0=$(date +%s%N); nmcli connection up "$HOME_NAME" >/dev/null 2>&1; wait_for 40 home_works; NORMAL=$(( ($(date +%s%N)-T0)/1000000 ))
"$HELPER" apply >/dev/null 2>&1      # makes the lock folder
( flock 9; sleep 40 ) 9>/run/nizho-hotspot-devices/lock & HOLD=$!
sleep 1; nmcli connection down "$HOME_NAME" >/dev/null 2>&1; T0=$(date +%s%N); nmcli connection up "$HOME_NAME" >/dev/null 2>&1; wait_for 40 home_works; HELD=$(( ($(date +%s%N)-T0)/1000000 ))
# While it waits for the lock, look at what it runs as: the domain wpa_supplicant may answer.
PID=$(systemctl show -p MainPID --value nizho-hotspot-rules.service)
LABEL=$(tr -d '\0' < "/proc/$PID/attr/current" 2>/dev/null)
kill $HOLD 2>/dev/null; HOLD=
case $LABEL in *:unconfined_t:*) pass "the helper started by the dispatcher runs as $LABEL";; *) fail "the helper started by the dispatcher does not run in unconfined_t: wpa_supplicant's answers will be refused" "label '$LABEL', unit $(rules_unit)";; esac
[ "$HELD" -le $((NORMAL + 3000)) ] && pass "with the helper's lock held, ordinary Wi-Fi connects in its normal time" "normal $NORMAL ms, with the lock held $HELD ms" || fail "ordinary Wi-Fi waited for the helper" "normal $NORMAL ms, with the lock held $HELD ms"
wait_for 45 sh -c '[ "$(systemctl show -p ActiveState --value nizho-hotspot-rules.service)" = inactive ]' && pass "the unit is done and did not fail" || fail "nizho-hotspot-rules.service: $(rules_unit)" "$(journalctl -b -u nizho-hotspot-rules --no-pager | tail -3)"

head_ "Start as $WHO, no password prompt (list 4)"
if id -nG "$WHO" | tr ' ' '\n' | grep -qx wheel; then fail "$WHO is an administrator; this check needs a normal account"; fi
# The gap: from the card being an access point to the blocked list's rules being loaded. Measured on the
# second start below, when there is an address on the list; here only the time to come up.
T0=$(date +%s); OUT=$(hotspot TurnOn); T1=$(date +%s)
if [ "$(state)" = on ] && is_ap; then pass "TurnOn from the session bus brought the hotspot up in $((T1-T0)) s" "$OUT"; else fail "TurnOn did not bring the hotspot up" "$OUT" "$(journalctl -b --since "-1min" --no-pager | grep -i 'polkit\|pkexec\|nizho-hotspot' | tail -6)"; exit 1; fi
check "no password was asked for (the journal shows no authentication request)" sh -c '! journalctl -b --since "-1min" --no-pager | grep -qi "polkit-agent-helper\|Authentication is required\|Operator of unix-session.*FAILED"'
check "the program was started by the session bus, as $WHO" sh -c "pgrep -u '$WHO' -x nizho-hotspot >/dev/null"
CODE=$(hotspot GetJoinCode | sed 's/^s "//; s/"$//')
NAME=$(printf '%s' "$CODE" | sed -n 's/^WIFI:T:WPA;S:\([^;]*\);P:.*$/\1/p'); PSK=$(printf '%s' "$CODE" | sed -n 's/^.*;P:\([^;]*\);;$/\1/p')
[ -n "$NAME" ] && [ -n "$PSK" ] && pass "join code has a name and a password (not printed here)" || { fail "join code could not be read"; exit 1; }
check "nothing was written to /etc/NetworkManager/system-connections" sh -c '! grep -rqs "Nizho Hotspot" /etc/NetworkManager/system-connections'
check "the profile belongs to $WHO" sh -c "nmcli -g connection.permissions connection show 'Nizho Hotspot' | grep -q 'user.*:$WHO'"
info "firewall zone of $AP" "$(firewall-cmd --get-zone-of-interface=$AP 2>&1)"

head_ "Another account, signed in at the screen (list 5)"
if [ -n "$SECOND" ] && id "$SECOND" >/dev/null 2>&1 && [ -S "/run/user/$(id -u "$SECOND")/bus" ] && loginctl list-sessions --no-legend | awk '{print $3, $4}' | grep -q "^$SECOND seat"; then
    SEEN=$(as "$SECOND" nmcli -t -f NAME connection show 2>/dev/null | grep -c '^Nizho Hotspot$')
    PW=$(as "$SECOND" nmcli -s -g 802-11-wireless-security.psk connection show "Nizho Hotspot" 2>/dev/null)
    [ "$SEEN" = 0 ] && pass "$SECOND does not see the profile" || fail "$SECOND sees the profile"
    [ -z "$PW" ] && pass "$SECOND cannot read the hotspot password" || fail "$SECOND read the hotspot password"
    as "$SECOND" busctl --user call org.nizho.Hotspot /org/nizho/Hotspot org.nizho.Hotspot1 GetJoinCode 2>/dev/null | grep -q "$PSK" && fail "$SECOND got the join code from its own session bus" || pass "$SECOND gets no join code"
    OUT=$(as "$SECOND" systemd-run --user --pipe --wait --quiet --collect pkexec "$HELPER" names 2>&1); RC=$?
    info "pkexec names as $SECOND (inactive session: expected to be refused)" "exit $RC"
else skip "no second account signed in at the screen: give its name as the second argument" "sudo -u is not a person at the screen, so it is not tried that way"; fi

head_ "WPA2 only (list 13)"
SCAN=$(in_ns $A_NS iw dev $A_IF scan 2>/dev/null | awk -v n="$NAME" '/^BSS /{p=0} $0 ~ "SSID: " n "$"{p=1} p')
if printf '%s' "$SCAN" | grep -qE 'Authentication suites: PSK( PSK/SHA-256)?$' && ! printf '%s' "$SCAN" | grep -qi 'SAE\|WPA:'; then pass "the beacon offers RSN with PSK only" "$(printf '%s' "$SCAN" | grep -i 'suites\|ciphers' | tr -s '\t ' ' ' | tr '\n' ';')"; else fail "the beacon is not WPA2 only" "$(printf '%s' "$SCAN" | grep -i 'RSN\|WPA\|suites\|ciphers' | tr '\n' ';')"; fi

head_ "Joining, names, wrong password (list 11)"
client_up $A_NS $A_IF $A_IP "$NAME" "$PSK"
wait_for 20 joined $A_NS $A_IF && wait_for 10 reach $A_NS && pass "device A joins and reaches this computer" || fail "device A did not join" "$(in_ns $A_NS iw dev $A_IF link)"
client_up $B_NS $B_IF $B_IP "$NAME" "wrong-$PSK"
SEEN_UNAUTH=0; LISTED=0; COUNTED=0
for _ in $(seq 1 150); do      # 30 seconds, five looks a second
    DUMP=$(iw dev $AP station dump)
    printf '%s' "$DUMP" | awk -v m="$MAC_B" '$1=="Station"{s=($2==m)} s && $1=="authorized:" && $2=="no"{f=1} END{exit !f}' && SEEN_UNAUTH=1
    "$HELPER" names 2>/dev/null | grep -q "^$MAC_B" && LISTED=1
    sleep 0.2
done
if [ $SEEN_UNAUTH = 1 ]; then
    [ $LISTED = 0 ] && pass "a device with the wrong password was seen by the kernel as not authorized, and never listed" || fail "a device with the wrong password was listed"
else skip "the kernel never showed the wrong-password device with 'authorized: no'" "so 'not listed' proves nothing here; a real card may behave differently"; fi
"$HELPER" block "$MAC_B" >/dev/null 2>&1; RC=$?; [ $RC = 3 ] && pass "and it cannot be blocked (exit 3)" || fail "block of a device that never joined: exit $RC"
OUT=$(in_session pkexec "$HELPER" names 2>&1) && pass "pkexec as $WHO works without a prompt" || fail "pkexec as $WHO failed" "$OUT"
in_session pkexec "$HELPER" watch >/dev/null 2>&1; RC=$?
[ $RC = 2 ] && pass "pkexec ... watch is refused (list 8)" || fail "pkexec ... watch was not refused: exit $RC"
check "ssh on this computer is refused from the hotspot" sh -c "! nsenter --net=/run/netns/$A_NS -- timeout 3 bash -c '</dev/tcp/$GW/22' 2>/dev/null"
client_up $B_NS $B_IF $B_IP "$NAME" "$PSK"
wait_for 20 joined $B_NS $B_IF && wait_for 10 reach $B_NS && pass "device B joins with the right password" || fail "device B did not join"
if in_ns $A_NS ping -c 2 -W 1 -q $B_IP >/dev/null 2>&1; then info "device A reaches device B: never claim that devices cannot reach each other"; else info "device A does not reach device B here (no claim without the real-card test)"; fi

head_ "Block (list 6)"
"$HELPER" block "$MAC_A" 2>/run/nzh-err; RC=$?
case $RC in 0) pass "block exit 0: device A is gone";; 4) fail "block exit 4: traffic stopped but still joined; the button must say Block internet" "$(cat /run/nzh-err)";; *) fail "block exit $RC" "$(cat /run/nzh-err)";; esac
check "device A is disconnected" sh -c "! nsenter --net=/run/netns/$A_NS -- iw dev $A_IF link | grep -q '^Connected to'"
sleep 15
joined $A_NS $A_IF && fail "device A joined again while blocked" || pass "device A is refused when it tries again"
denied "$MAC_A" && pass "wpa_supplicant has the address on its own list" || fail "the address is not on wpa_supplicant's list" "$(wpa deny_acl show | head -3)"
# The traffic rule alone: let it join again behind the helper's back, and it still gets nothing.
wpa deny_acl del_mac "$MAC_A" >/dev/null
if wait_for 40 joined $A_NS $A_IF; then
    sleep 3; reach $A_NS && fail "the traffic rule does not stop a blocked address that is joined" || pass "joined again without the list, the traffic rule still stops it"
else skip "device A did not join again, so the traffic rule was not tried by itself"; fi
"$HELPER" apply 2>/run/nzh-err; RC=$?; [ $RC = 0 ] && denied "$MAC_A" && pass "apply puts it back on the list (exit 0)" || fail "apply: exit $RC" "$(cat /run/nzh-err)"
reach $A_NS && fail "device A's traffic passes while blocked" || pass "device A's traffic is stopped"
reach $B_NS && pass "device B is unaffected" || fail "device B lost its connection"
grep -qx "$MAC_A" "$LIST" && pass "the list holds the address" || fail "the list does not hold the address"
check "a watcher renews the rules" watcher
info "how the watcher runs" "$(systemctl list-units --no-legend 'run-*.service' 2>/dev/null | head -3)"

head_ "Still blocked after a held lock and three minutes (list 6)"
( flock 9; sleep 15 ) 9>/run/nizho-hotspot-devices/lock & HOLD=$!
sleep 16; HOLD=
check "the watcher is still there after the change lock was held for 15 s" watcher
say "      waiting 180 s: an entry lives 60 s when nobody renews it"
sleep 180
in_rules "$MAC_A" && ! reach $A_NS && pass "still blocked after three minutes" || fail "the block lapsed" "$(nft list table netdev nizho_hotspot 2>&1 | head -8)"
"$HELPER" block "$MAC_B" >/dev/null 2>&1
pkill -f 'nizho-hotspot-devices watch'; sleep 1
"$HELPER" unblock "$MAC_B" 2>/run/nzh-err; RC=$?
[ $RC = 0 ] && watcher && pass "unblock of another address started a watcher again" || fail "after unblock of another address: exit $RC, watcher $(watcher && echo yes || echo no)" "$(cat /run/nzh-err)"
sleep 75
in_rules "$MAC_A" && pass "and device A is still blocked 75 s later" || fail "device A's block lapsed after another address was unblocked"
wait_for 30 joined $B_NS $B_IF || info "device B did not rejoin by itself after its unblock"

head_ "The calls of the button and the Settings page, as $WHO (docs/HOTSPOT-DBUS.md)"
hotspot GetSituation | grep -q '"can" s "yes"' && pass "GetSituation says a hotspot is possible" || fail "GetSituation" "$(hotspot GetSituation)"
wait_for 30 joined $B_NS $B_IF
hotspot GetDevices | grep -q "$MAC_B" && pass "GetDevices has device B" || fail "GetDevices" "$(hotspot GetDevices)"
hotspot GetBlocked | grep -q "$MAC_A" && pass "GetBlocked has device A" || fail "GetBlocked" "$(hotspot GetBlocked)"
N0=$(journalctl -b --since "-10s" --no-pager | grep -c 'pkexec.*nizho-hotspot-devices'); for _ in 1 2 3 4 5; do hotspot GetDevices >/dev/null; done
N1=$(journalctl -b --since "-10s" --no-pager | grep -c 'pkexec.*nizho-hotspot-devices'); [ $((N1-N0)) -le 1 ] && pass "five looks at the list start the root helper at most once" || info "the root helper was started $((N1-N0)) times for five looks (a device without an address is asked for again after 5 s)"
OUT=$(hotspot Block s "$MAC_B"); [ "$OUT" = 's "gone"' ] && ! joined $B_NS $B_IF && pass "Block says gone, and device B is" || fail "Block" "$OUT"
OUT=$(hotspot Block s "$MAC_B"); printf '%s' "$OUT" | grep -qi 'not connected' && pass "blocking it again says it is not connected any more" || fail "Block of a device that left" "$OUT"
OUT=$(hotspot Unblock s "$MAC_B"); [ "$OUT" = 's "done"' ] && pass "Unblock says done" || fail "Unblock" "$OUT"
wait_for 45 joined $B_NS $B_IF && pass "device B is back by itself" || info "device B did not rejoin by itself"
hotspot NewPassword >/dev/null; NEW=$(hotspot GetPassword | sed 's/^s "//; s/"$//')
[ "$(state)" = on ] && [ -n "$NEW" ] && [ "$NEW" != "$PSK" ] && pass "NewPassword: the hotspot is on again with another password" || fail "NewPassword: state $(state)"
sleep 12; joined $B_NS $B_IF && fail "device B is still in with the old password" || pass "device B, with the old password, is out"
in_rules "$MAC_A" && denied "$MAC_A" && pass "device A is still blocked after that restart" || fail "the block was lost when the password changed"
PSK=$NEW; client_up $B_NS $B_IF $B_IP "$NAME" "$PSK"; client_up $A_NS $A_IF $A_IP "$NAME" "$PSK"; wait_for 20 joined $B_NS $B_IF

head_ "The watcher is killed (list 8)"
pkill -9 -f 'nizho-hotspot-devices watch'
if wait_for 8 watcher; then
    pass "systemd started the killed watcher again"
    sleep 70; in_rules "$MAC_A" && pass "and the block is still there 70 s later" || fail "the block lapsed although the watcher came back"
else
    info "the killed watcher did not come back by itself"
    sleep 70; in_rules "$MAC_A" && fail "entries did not lapse without a watcher" || pass "without a watcher the entries lapse within 70 s (nothing stays cut)"
fi
"$HELPER" apply 2>/run/nzh-err; RC=$?
{ [ $RC = 0 ] || [ $RC = 4 ]; } && watcher && in_rules "$MAC_A" && pass "the next apply loads the list and starts a new watcher (exit $RC)" || fail "apply after a killed watcher: exit $RC" "$(cat /run/nzh-err)"

head_ "A changed address gets in (the limit we state)"
set_mac $A_NS $A_IF 02:00:00:00:aa:01
client_up $A_NS $A_IF $A_IP "$NAME" "$PSK"
wait_for 20 joined $A_NS $A_IF && wait_for 10 reach $A_NS && pass "the same device with another address joins: blocking works by address, not by device" || fail "a changed address did not get in (check the wording, it would be too modest)"
set_mac $A_NS $A_IF "$MAC_A"

head_ "Twelve addresses on the list (list 7)"
cp "$LIST" /run/nzh-list-keep
for i in 1 2 3 4 5 6 7 8 9 a b; do echo "02:00:00:00:cc:0$i"; done >> "$LIST"
T0=$(date +%s%N); "$HELPER" apply 2>/run/nzh-err; RC=$?; MS=$(( ($(date +%s%N)-T0)/1000000 ))
[ $RC = 0 ] && [ $MS -le 8000 ] && pass "apply with twelve addresses: exit 0 in $MS ms" || fail "apply with twelve addresses: exit $RC in $MS ms" "$(cat /run/nzh-err)"
hotspot TurnOff >/dev/null; T0=$(date +%s); OUT=$(hotspot TurnOn); T1=$(date +%s)
[ "$(state)" = on ] && is_ap && pass "the hotspot starts with twelve addresses on the list, in $((T1-T0)) s" || fail "the hotspot does not start with twelve addresses on the list" "$OUT"
cp /run/nzh-list-keep "$LIST"; "$HELPER" apply >/dev/null 2>&1

head_ "Turning off: back to the earlier Wi-Fi, nothing left (list 9, 10)"
hotspot TurnOff >/dev/null
clean_end "after turning off" 5

head_ "The gap at the start, and the block after off and on (list 13)"
( while :; do
    [ -s /run/nzh-t-ap ] || { is_ap && date +%s%N > /run/nzh-t-ap; }
    [ -s /run/nzh-t-rules ] || { in_rules "$MAC_A" && date +%s%N > /run/nzh-t-rules; }
    [ -s /run/nzh-t-ap ] && [ -s /run/nzh-t-rules ] && exit 0
    sleep 0.02
  done ) & GAP_PID=$!
hotspot TurnOn >/dev/null
wait_for 20 test -s /run/nzh-t-rules; kill $GAP_PID 2>/dev/null; GAP_PID=
if [ -s /run/nzh-t-ap ] && [ -s /run/nzh-t-rules ]; then
    pass "the list is loaded again at the start" "WRITE DOWN: $(( ( $(cat /run/nzh-t-rules) - $(cat /run/nzh-t-ap) ) / 1000000 )) ms from 'the card is an access point' to 'the rules are loaded' (measured in steps of about 20 ms plus the time of the two commands)"
else fail "the list was not loaded at the start"; fi
client_up $A_NS $A_IF $A_IP "$NAME" "$PSK"; sleep 15
joined $A_NS $A_IF && fail "device A joined after off and on" || pass "device A is still refused after off and on"
"$HELPER" unblock "$MAC_A" 2>/run/nzh-err; RC=$?
[ $RC = 0 ] && pass "unblock exit 0" || fail "unblock exit $RC" "$(cat /run/nzh-err)"
wait_for 30 joined $A_NS $A_IF && wait_for 10 reach $A_NS && pass "device A is back after unblock" || fail "device A did not come back after unblock"

head_ "The hotspot ends by itself (list 9)"
"$HELPER" block "$MAC_A" >/dev/null 2>&1
pkill -9 -u "$WHO" -x nizho-hotspot
wait_for 20 sh -c "! iw dev $AP info | grep -q 'type AP'" && pass "the program was killed: NetworkManager ended the hotspot" || fail "the hotspot stayed up after the program was killed"
clean_end "after the program was killed" 80
hotspot TurnOn >/dev/null; wait_for 10 in_rules "$MAC_A"
systemctl restart NetworkManager; sleep 5
[ "$(state)" != on ] && ! is_ap && pass "NetworkManager restarted: the hotspot is off" || fail "the hotspot is still on after a NetworkManager restart"
nmcli connection up "$HOME_NAME" >/dev/null 2>&1
clean_end "after a NetworkManager restart" 80
grep -qx "$MAC_A" "$LIST" && pass "the list is kept" || fail "the list was lost"
hotspot TurnOn >/dev/null; wait_for 10 in_rules "$MAC_A"
systemctl restart wpa_supplicant; sleep 5
is_ap && info "the hotspot is still up after a wpa_supplicant restart" || pass "wpa_supplicant restarted: the hotspot is off"
hotspot TurnOff >/dev/null 2>&1; nmcli connection up "$HOME_NAME" >/dev/null 2>&1
clean_end "after a wpa_supplicant restart" 80
systemctl restart firewalld; sleep 3
info "after a firewalld restart" "zone of $AP: $(firewall-cmd --get-zone-of-interface=$AP 2>&1)"

head_ "The helper is stuck, with an address on the list (list 12)"
hotspot TurnOn >/dev/null; wait_for 10 in_rules "$MAC_A"
grep -qx "$MAC_A" "$LIST" && in_rules "$MAC_A" && pass "an address is blocked and its rule is loaded before the helper is held up" || fail "set-up: no blocked address"
( flock 9; sleep 45 ) 9>/run/nizho-hotspot-devices/lock & HOLD=$!
sleep 1; T0=$(date +%s); hotspot TurnOff >/dev/null; T1=$(date +%s)
[ $((T1-T0)) -le 10 ] && ! is_ap && pass "TurnOff answered in $((T1-T0)) s with the helper's lock held" || fail "TurnOff took $((T1-T0)) s with the helper's lock held"
in_rules "$MAC_A" && info "the rule is still there while the helper is stuck (expected; it must go by itself)"
clean_end "with the helper stuck" 80
kill $HOLD 2>/dev/null; HOLD=

head_ "Auto-off after five minutes with nobody joined (list 9)"
client_down $A_NS; client_down $B_NS
hotspot SetAutoOff u 5 >/dev/null
hotspot TurnOn >/dev/null; T0=$(date +%s)
sleep 240; is_ap && pass "still on after four minutes" || fail "off before its time"
wait_for 100 sh -c "! iw dev $AP info | grep -q 'type AP'" && pass "off by itself after $(( $(date +%s) - T0 )) s" || fail "not off after $(( $(date +%s) - T0 )) s"
clean_end "after auto-off" 10
hotspot SetAutoOff u 10 >/dev/null 2>&1

head_ "Another hotspot: blocked there too, and never started by us (list 3, 10)"
nmcli connection add type wifi ifname $AP con-name nzh-plasma-hotspot autoconnect no ssid nzh-other mode ap wifi.band bg \
    wifi-sec.key-mgmt wpa-psk wifi-sec.psk nzh-other-pass ipv4.method shared ipv6.method disabled >/dev/null
nmcli connection up nzh-plasma-hotspot >/dev/null 2>&1
if nmcli -g GENERAL.CONNECTION device show $AP | grep -qx nzh-plasma-hotspot; then
    grep -qx "$MAC_A" "$LIST" || fail "set-up: device A's address should still be on the list here"
    # The case of 24 December: only the dispatcher loads this one. Without wpa_supplicant's answer only the
    # first address on the list was sent, so three are on it and each is looked for.
    "$HELPER" apply; cp "$LIST" /run/nzh-list-keep; echo 02:00:00:00:cc:01 >> "$LIST"; echo 02:00:00:00:cc:02 >> "$LIST"
    nmcli connection down nzh-plasma-hotspot >/dev/null 2>&1; sleep 2; nmcli connection up nzh-plasma-hotspot >/dev/null 2>&1
    wait_for 15 denied 02:00:00:00:cc:02 && denied 02:00:00:00:cc:01 && denied "$MAC_A" && pass "the dispatcher's helper put all three blocked addresses on wpa_supplicant's list" || fail "wpa_supplicant does not refuse every blocked address on a hotspot started elsewhere" "$(wpa deny_acl show | head -5)" "$(journalctl -b -u nizho-hotspot-rules --no-pager | tail -3)"
    cp /run/nzh-list-keep "$LIST"
    wait_for 15 in_rules "$MAC_A" && pass "the dispatcher loaded the list on a hotspot our program did not start" || fail "a hotspot started elsewhere has no rule for the blocked address" "$(nft list ruleset | grep -A6 nizho_hotspot | head -8)"
    client_up $A_NS $A_IF $A_IP nzh-other nzh-other-pass; sleep 15
    reach $A_NS && fail "the blocked address has traffic on the other hotspot" || pass "the blocked address is stopped on the other hotspot as well"
    client_down $A_NS
    hotspot TurnOn >/dev/null; hotspot TurnOff >/dev/null; sleep 8
    nmcli -t -f NAME connection show --active | grep -qx nzh-plasma-hotspot && fail "turning ours off started the other hotspot" || pass "the other hotspot stayed off"
else skip "the other hotspot could not be started for this check"; fi
nmcli connection down nzh-plasma-hotspot >/dev/null 2>&1; nmcli connection up "$HOME_NAME" >/dev/null 2>&1
clean_end "after the other hotspot ended" 30
"$HELPER" unblock "$MAC_A" >/dev/null 2>&1

head_ "first-only on the profile Phone Transfer (list 9, 11)"
nmcli connection add type wifi ifname $AP con-name "Phone Transfer" autoconnect no ssid nzh-transfer mode ap wifi.band bg \
    wifi-sec.key-mgmt wpa-psk wifi-sec.proto rsn wifi-sec.pairwise ccmp wifi-sec.group ccmp wifi-sec.pmf 1 wifi-sec.psk nzh-transfer-1 \
    ipv4.method shared ipv6.method disabled >/dev/null
nmcli connection up "Phone Transfer" >/dev/null 2>&1
if is_ap; then
    client_up $A_NS $A_IF $A_IP nzh-transfer wrong-password-1; sleep 6      # first to arrive, never authorized
    client_up $B_NS $B_IF $B_IP nzh-transfer nzh-transfer-1
    wait_for 20 joined $B_NS $B_IF
    "$HELPER" first-only 2>/run/nzh-err; RC=$?
    { [ $RC = 0 ] || [ $RC = 4 ]; } && pass "first-only exit $RC" "$(cat /run/nzh-err)" || fail "first-only exit $RC" "$(cat /run/nzh-err)"
    nft list table netdev nizho_hotspot_first 2>/dev/null | grep -q "!= $MAC_B drop" && pass "the device kept is B, which passed the password, not A, which came first without it" || fail "the wrong device was kept" "$(nft list table netdev nizho_hotspot_first 2>&1 | head -12)"
    reach $B_NS && pass "the kept device still has traffic" || fail "the kept device lost its traffic"
    client_up $A_NS $A_IF $A_IP nzh-transfer nzh-transfer-1; sleep 12
    reach $A_NS && fail "a second device has traffic after first-only" || pass "a second device with the right password has no traffic"
    joined $A_NS $A_IF && info "the second device could still join (never say that only one phone can join)" || info "the second device was also refused when joining"
    nmcli connection down "Phone Transfer" >/dev/null 2>&1; nmcli connection up "$HOME_NAME" >/dev/null 2>&1
    clean_end "after first-only and its hotspot ending" 30
else skip "the Phone Transfer hotspot could not be started for this check"; fi

head_ "Sleep, with an address on the list (laptop list; here only if the VM can sleep)"
if [ "${SLEEP:-}" = 1 ] && grep -qw mem /sys/power/state 2>/dev/null && command -v rtcwake >/dev/null; then
    hotspot TurnOn >/dev/null
    client_up $A_NS $A_IF $A_IP "$NAME" "$PSK"; wait_for 20 joined $A_NS $A_IF
    "$HELPER" block "$MAC_A" >/dev/null 2>&1
    grep -qx "$MAC_A" "$LIST" && in_rules "$MAC_A" && pass "an address is blocked and its rule is loaded before sleep" || fail "set-up: no blocked address before sleep"
    rtcwake -m mem -s 20 >/dev/null 2>&1; sleep 8
    is_ap && fail "the hotspot is on after waking" || pass "off after sleep, and it stays off"
    clean_end "after sleep" 30
    "$HELPER" unblock "$MAC_A" >/dev/null 2>&1
else skip "sleep was not tried here (SLEEP=1 tries it); use the lid of a real laptop"; fi

head_ "SELinux (list 14)"
if command -v ausearch >/dev/null; then
    # The denial of 24 December, by its own shape, wherever it comes from.
    N=$(ausearch -m avc -ts $START 2>/dev/null | grep -c 'nizho-hotspot-reply')
    [ "$N" = 0 ] && pass "wpa_supplicant's answers to the helper were never refused" || fail "wpa_supplicant's answers were refused $N times" "$(ausearch -m avc -ts $START 2>/dev/null | grep nizho-hotspot-reply | tail -2)"
    [ "$(getenforce)" = Enforcing ] && pass "SELinux is still enforcing" || fail "SELinux is $(getenforce)"
    AVC=$(ausearch -m avc -ts $START 2>/dev/null | grep -i 'wpa_supplicant\|nizho\|nft\|NetworkManager\|dispatcher\|systemd-run\|pkexec' | head -6)
    [ -z "$AVC" ] && pass "no SELinux denials for wpa_supplicant, the reply socket, the dispatcher, nft or systemd-run since the start" || fail "SELinux denials" "$AVC"
else skip "ausearch is not installed"; fi
[ -f /run/nzh-hotspot.pcap ] && info "capture" "$(tcpdump -r /run/nzh-hotspot.pcap 'type mgt subtype deauth' 2>/dev/null | wc -l) deauthentication frames seen on hwsim0"

[ "$FAILN" = 0 ] && [ "$SKIPN" = 0 ]
