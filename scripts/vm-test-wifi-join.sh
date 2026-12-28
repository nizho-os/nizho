#!/usr/bin/env bash
# Run INSIDE a booted Nizho test VM, as root:   sudo bash vm-test-wifi-join.sh [-b] USER
#
# USER is signed in at the VM's screen, with the screen unlocked and Settings closed.
# -b  also asks for one join by hand in the top bar's Wi-Fi list (it waits two minutes for it). Without
#     it that check is skipped, and a run with a skipped check does not count for that point.
#
# NEVER run this on a real computer: it loads mac80211_hwsim (two pretend Wi-Fi cards), changes where
# NetworkManager looks for the internet, adds and removes a saved network and lets USER mark a network as
# home without the administrator password while it runs. It refuses to run outside a virtual machine.
#
# What it checks, in the Wi-Fi page of the real Settings window (read and pressed through the desktop's
# accessibility bus, as a screen reader does), against the moment NetworkManager says the card is connected:
#   1. the right password: the page says Connected at most 2 seconds after NetworkManager, and later that no
#      internet was found there (the made-up router has none), although the VM is online by its cable;
#   2. a wrong password is refused in words, and the right one, given within 2 seconds, joins; one saved
#      network is left, with the right password;
#   3. the same as 1 while the check for the internet hangs (a server that takes the question and never
#      answers); the check is timed, and if it was not slow this proves nothing and fails;
#   4. another program joins while Settings is open: the page follows by itself, also in 2 seconds. First
#      nmcli as USER; with -b the top bar, by hand;
#   5. the Home network switch: when the change is not allowed it goes back and the page says why. Allowed, it
#      shows on at once and never off again, read for 60 seconds (WATCH=n for another time): not while it is
#      saved, not after it, not after "Look for networks again". The saved network and the firewall zone are
#      home at the end.
#
# Not here: the password question itself (a rule answers it, first with no, then with yes), real cards, and what the page looks like.
#
# Needs dnsmasq, iw and wpa_supplicant in the VM. Takes about 4 minutes; on a version with the fault longer,
# as each wait for "Connected" gives up only after 90 seconds. Everything made here is removed on exit.

set -u
BAR=0
[ "${1:-}" = -b ] && { BAR=1; shift; }
WHO=${1:-}
WL=wlan0
AP_NS=nzh-join; AP_IF=wlan1; NET=nzh-join-net
PSK=nzh-join-pass-1; WRONG=nzh-join-wrong-1
ROUTER=10.95.0
LIMIT=2.0
WATCH=${WATCH:-60}
CONF=/etc/NetworkManager/conf.d/zz-nzh-join.conf
RULE=/etc/polkit-1/rules.d/49-nzh-join.rules
DRIVER=/run/nzh-join-drive.py
APP=nzh-join-settings
PASSN=0; FAILN=0; SKIPN=0

say()  { printf '%s\n' "$*"; }
pass() { PASSN=$((PASSN+1)); say "PASS  $1"; shift; for l in "$@"; do say "        $l"; done; }
fail() { FAILN=$((FAILN+1)); say "FAIL  $1"; shift; for l in "$@"; do say "        $l"; done; }
skip() { SKIPN=$((SKIPN+1)); say "SKIP  $1"; shift; for l in "$@"; do say "        $l"; done; }
info() { say "INFO  $1"; shift; for l in "$@"; do say "        $l"; done; }
head_() { say ""; say "== $* =="; }
check() { local what=$1; shift; if "$@"; then pass "$what"; else fail "$what"; fi; }

[ "$(id -u)" = 0 ] || { say "run as root inside the test VM"; exit 2; }
systemd-detect-virt --vm -q || { say "this is not a virtual machine; refusing to run"; exit 2; }
[ -n "$WHO" ] && id "$WHO" >/dev/null 2>&1 || { say "usage: vm-test-wifi-join.sh [-b] USER"; exit 2; }
WHO_UID=$(id -u "$WHO")
[ -S "/run/user/$WHO_UID/bus" ] || { say "$WHO has no session bus: sign that account in at the VM's screen first"; exit 2; }
for tool in dnsmasq iw wpa_supplicant nmcli ip busctl python3 firewall-cmd nizho-settings-gtk; do command -v $tool >/dev/null || { say "missing: $tool"; exit 2; }; done

as_user() { sudo -u "$WHO" env XDG_RUNTIME_DIR="/run/user/$WHO_UID" DBUS_SESSION_BUS_ADDRESS="unix:path=/run/user/$WHO_UID/bus" "$@"; }
# In the user's own service manager, where the desktop starts programs too: polkit then takes them for the
# person at the screen. A plain "sudo -u" stays in root's session, where joining a network is refused.
at_screen() { as_user systemd-run --user --quiet --collect --wait --pipe "$@"; }
in_ns() { ip netns exec "$AP_NS" "$@"; }
wait_for() { local n=$1; shift; while [ "$n" -gt 0 ]; do "$@" && return 0; sleep 1; n=$((n-1)); done; return 1; }
drive() { as_user python3 -I "$DRIVER" "$@" 2>&1; }
field() { printf '%s\n' "$2" | sed -n "s/^$1=//p" | tail -1; }        # name, what the driver printed
ours()  { local u; for u in $(nmcli -g UUID,TYPE connection show | sed -n 's/:802-11-wireless$//p'); do
    [ "$(nmcli -g 802-11-wireless.ssid connection show uuid "$u" 2>/dev/null)" = "$NET" ] && printf '%s\n' "$u"; done; return 0; }
# Which of the two made-up passwords a saved network has: right, wrong, or what came instead.
which_password() { case $1 in "$PSK") echo right ;; "$WRONG") echo wrong ;; "") echo none ;; *) echo "another one" ;; esac; }
saved_password() { # its UUID
    local got code; got=$(nmcli -s -g 802-11-wireless-security.psk connection show uuid "$1" 2>/run/nzh-join-asked-nm); code=$?
    if [ $code = 0 ]; then which_password "$got"; else echo "no answer (nmcli ended with $code: $(head -1 /run/nzh-join-asked-nm))"; fi; }
password_in_file() { # its UUID
    local file; [ -n "$1" ] || { echo "no network"; return; }; file=$(grep -lsF "uuid=$1" /etc/NetworkManager/system-connections/* /run/NetworkManager/system-connections/* | head -1)
    if [ -n "$file" ]; then echo "$(which_password "$(sed -n 's/^psk=//p' "$file")") (${file%/*})"; else echo "no file"; fi; }
one_ours()  { [ "$(ours | grep -c .)" = 1 ]; }
forget()    { local u; for u in $(ours); do nmcli connection delete uuid "$u" >/dev/null 2>&1; done; }
card_free() { [ "$(nmcli -g GENERAL.STATE device show $WL 2>/dev/null | cut -d' ' -f1)" = 30 ]; }
card_up()   { [ "$(nmcli -g GENERAL.STATE device show $WL 2>/dev/null | cut -d' ' -f1)" = 100 ]; }
quick()     { awk -v a="$1" -v b="$LIMIT" 'BEGIN { exit !(a != "" && a + 0 <= b + 0) }'; }

# The verdict on one join: what the driver measured, and what the check is called.
judge() { # what the driver printed, what
    local late; late=$(field late "$1")
    if [ -z "$(field up "$1")" ]; then fail "$2: NetworkManager did not connect, so nothing was measured" "$1"
    elif [ -z "$late" ]; then fail "$2: the page did not say Connected" "$1"
    elif quick "$late"; then pass "$2: the page said Connected $late s after NetworkManager" "NetworkManager needed $(field up "$1") s"
    else fail "$2: the page said Connected only $late s after NetworkManager (at most $LIMIT)" "$1"; fi
}

cleanup() {
    say ""; say "== Cleaning up =="
    [ -n "${WATCHER:-}" ] && kill "$WATCHER" 2>/dev/null
    as_user systemctl --user stop "$APP" >/dev/null 2>&1
    [ "${A11Y:-}" = "b false" ] && as_user busctl --user set-property org.a11y.Bus /org/a11y/bus org.a11y.Status IsEnabled b false >/dev/null 2>&1
    forget
    rm -f "$CONF" "$RULE"; nmcli general reload conf >/dev/null 2>&1
    for p in $(cat /run/nzh-join-pids 2>/dev/null); do kill "$p" 2>/dev/null; done
    ip netns del $AP_NS 2>/dev/null
    modprobe -r mac80211_hwsim 2>/dev/null
    rm -f /run/nzh-join*
    say "passed $PASSN, failed $FAILN, skipped $SKIPN"
    [ "$SKIPN" = 0 ] || say "A skipped check is not a passed one."
}
if as_user busctl --user status org.nizho.settings >/dev/null 2>&1; then say "Settings is open: close it first"; exit 2; fi
if [ -d /sys/module/mac80211_hwsim ]; then say "mac80211_hwsim is loaded already: end the other test first"; exit 2; fi
trap cleanup EXIT
trap 'exit 130' INT TERM

# A made-up keyboard: it presses the key named by each line written to the pipe. The row of a network that
# is not saved has nothing that a program can press; people click it, or use Tab, the arrows and Enter.
mkfifo -m 600 /run/nzh-join-keys && chown "$WHO" /run/nzh-join-keys
cat > /run/nzh-join-keyboard.py <<'PY'
import fcntl, os, struct, time
KEYS = {b"enter": 28, b"tab": 15, b"up": 103, b"down": 108}
dev = os.open("/dev/uinput", os.O_WRONLY)
fcntl.ioctl(dev, 0x40045564, 1)                                                           # UI_SET_EVBIT EV_KEY
for code in KEYS.values():
    fcntl.ioctl(dev, 0x40045565, code)                                                    # UI_SET_KEYBIT
fcntl.ioctl(dev, 0x405C5503, struct.pack("4H80sI", 3, 1, 1, 1, b"nzh-join keyboard", 0))  # UI_DEV_SETUP
fcntl.ioctl(dev, 0x5501)                                                                  # UI_DEV_CREATE
pipe = os.open("/run/nzh-join-keys", os.O_RDWR)                                           # open both ways it never ends
while True:
    for name in os.read(pipe, 64).split():
        for kind, code, value in ((1, KEYS[name], 1), (0, 0, 0), (1, KEYS[name], 0), (0, 0, 0)):
            os.write(dev, struct.pack("llHHi", 0, 0, kind, code, value))
            time.sleep(0.02)
PY
# Brings Settings to the front, where those keys go.
cat > /run/nzh-join-front.js <<'JS'
for (const w of workspace.windowList()) if (String(w.resourceClass) === "org.nizho.settings") workspace.activeWindow = w;
JS
chmod 644 /run/nzh-join-front.js
to_the_front() {
    local n; n=$(as_user busctl --user call org.kde.KWin /Scripting org.kde.kwin.Scripting loadScript ss /run/nzh-join-front.js nzh-join-front 2>/dev/null | cut -d' ' -f2)
    [ -n "$n" ] && as_user busctl --user call org.kde.KWin "/Scripting/Script$n" org.kde.kwin.Script run >/dev/null 2>&1
    sleep 1; as_user busctl --user call org.kde.KWin /Scripting org.kde.kwin.Scripting unloadScript s nzh-join-front >/dev/null 2>&1
}

# Reads and presses the Settings window over the accessibility bus. Every time is counted in one process,
# with the state of the card, so the two can be compared. Prints name=value lines.
cat > "$DRIVER" <<'PY'
import subprocess, sys, threading, time
import gi
gi.require_version("Atspi", "2.0")
from gi.repository import Atspi, Gio, GLib

NM = "org.freedesktop.NetworkManager"
Atspi.init()
Atspi.set_timeout(3000, 3000)
AGAIN = "Look for networks again"
KEYS = "/run/nzh-join-keys"


def tell(name, value):
    print(f"{name}={value}", flush=True)


def inside(node):
    """The node and all below it; what went away meanwhile is left out."""
    try:
        node.clear_cache_single()
        yield node
        count = node.get_child_count()
    except GLib.Error:
        return
    for i in range(count):
        try:
            child = node.get_child_at_index(i)
        except GLib.Error:
            continue
        if child is not None:
            yield from inside(child)


def is_on(node, state):
    try:
        return node.get_state_set().contains(state)
    except GLib.Error:
        return False


def named(node):
    try:
        return node.get_name() or ""
    except GLib.Error:
        return ""


def find(root, name, role=None):
    for node in inside(root):
        if named(node) == name and (role is None or node.get_role() == role):
            return node
    return None


def until(seconds, look, pause=0.05):
    end = time.monotonic() + seconds
    while True:
        got = look()
        if got:
            return got
        if time.monotonic() >= end:
            return None
        time.sleep(pause)


def window():
    desktop = Atspi.get_desktop(0)
    desktop.clear_cache()
    for i in range(desktop.get_child_count()):
        try:
            app = desktop.get_child_at_index(i)
        except GLib.Error:
            continue
        if app is not None and find(app, AGAIN):
            return app
    return None


def need(what, thing):
    if not thing:
        tell("missing", what)
        sys.exit(3)
    return thing


def press(node):
    need("a way to press " + named(node), node.get_n_actions() > 0 and node.do_action(0))


def words_in(node):
    return [w for w in (named(n) for n in inside(node)) if w]


def row_of(app, net):
    """The words in the list's row for a network."""
    for node in inside(app):
        try:
            if node.get_role() == Atspi.Role.LIST_ITEM:
                words = words_in(node)
                if net in words:
                    return words
        except GLib.Error:
            continue
    return []


class Card(threading.Thread):
    """Notes the moment NetworkManager says the Wi-Fi card is connected."""

    def __init__(self):
        super().__init__(daemon=True)
        self.up, self.ready = None, threading.Event()
        self.start()
        need("NetworkManager", self.ready.wait(10))

    def run(self):
        context = GLib.MainContext.new()
        context.push_thread_default()
        bus = Gio.bus_get_sync(Gio.BusType.SYSTEM)

        def heard(_bus, _who, _path, _iface, _signal, given):
            if given.unpack()[0] == 100 and self.up is None:
                self.up = time.monotonic()

        ask = lambda path, iface, call, args: bus.call_sync(NM, path, iface, call, args, None, 0, 5000).unpack()
        for path in ask("/org/freedesktop/NetworkManager", NM, "GetDevices", None)[0]:
            kind = ask(path, "org.freedesktop.DBus.Properties", "Get", GLib.Variant("(ss)", (NM + ".Device", "DeviceType")))[0]
            if kind == 2:
                bus.signal_subscribe(NM, NM + ".Device", "StateChanged", path, None, 0, heard)
        # An answered question means that the subscription before it is in place. (NetworkManager lets
        # only root call Ping.)
        ask("/org/freedesktop/NetworkManager", "org.freedesktop.DBus.Properties", "Get", GLib.Variant("(ss)", (NM, "State")))
        self.ready.set()
        GLib.MainLoop.new(context, False).run()


def see(app, net, card, start, seconds=90):
    """Waits for the row to say Connected, and says when, against the card."""
    # "Connected", or already more: "Connected, but no internet was found."
    said = until(seconds, lambda: any(w.startswith("Connected") for w in row_of(app, net)[1:]) and time.monotonic())
    if card.up:
        tell("up", f"{card.up - start:.2f}")
    if said:
        tell("said", f"{said - start:.2f}")
    if said and card.up:
        tell("late", f"{max(0.0, said - card.up):.2f}")
    if not said:
        tell("row", " | ".join(row_of(app, net)))


def key(which):
    with open(KEYS, "w") as keys:
        keys.write(which + "\n")
    time.sleep(0.25)


def says(app, net, words, seconds):
    start = time.monotonic()
    if until(float(seconds), lambda: words in row_of(app, net)):
        tell("after", f"{time.monotonic() - start:.0f}")
    else:
        tell("row", " | ".join(row_of(app, net)))


def opened(app, net):
    """Opens the details of a network: by its button, or, as one that is not saved has none, with the keyboard."""
    def rows():
        for node in inside(app):
            if named(node) == "Networks" and node.get_role() == Atspi.Role.LIST:
                return [n for n in map(node.get_child_at_index, range(node.get_child_count())) if n and n.get_role() == Atspi.Role.LIST_ITEM]
        return []

    def places():
        """Where the network's row is, and where the keyboard is, in the list."""
        all_rows = rows()
        mine = [i for i, n in enumerate(all_rows) if net in words_in(n)]
        here = [i for i, n in enumerate(all_rows) if is_on(n, Atspi.StateType.FOCUSED)]
        return (mine[0] if mine else None, here[0] if here else None)

    need("the row of " + net, until(30, lambda: places()[0] is not None))
    button = find(app, "Details for " + net)
    if button:
        return press(button)
    need("Settings in front of the other windows", until(5, lambda: in_front(app)))
    for _ in range(80):
        mine, here = places()
        if mine is not None and mine == here:
            return key("enter")
        key("tab" if mine is None or here is None else "down" if here < mine else "up")
    need("the keyboard in the row of " + net, None)


def in_front(app):
    return any(is_on(app.get_child_at_index(i), Atspi.StateType.ACTIVE) for i in range(app.get_child_count()))


def typed(app, password):
    def field():
        for node in inside(app):
            if is_on(node, Atspi.StateType.EDITABLE) and is_on(node, Atspi.StateType.SHOWING) and is_on(node, Atspi.StateType.SENSITIVE):
                if node.get_role() == Atspi.Role.PASSWORD_TEXT:
                    return node
        return None
    need("text in the password field", need("a password field", until(10, field)).set_text_contents(password))
    join = until(5, lambda: next((n for n in inside(app) if named(n) == "Join" and n.get_role() == Atspi.Role.PUSH_BUTTON and is_on(n, Atspi.StateType.SENSITIVE)), None))
    press(need("Join", join))
    return time.monotonic()


def join(app, net, password):
    card = Card()
    opened(app, net)
    see(app, net, card, typed(app, password))


def twice(app, net, wrong, right):
    opened(app, net)
    start = typed(app, wrong)
    refusal = until(90, lambda: next((w for w in words_in(app) if w.startswith("Could not connect. Check the password")), None))
    if not refusal:
        tell("row", " | ".join(row_of(app, net)))
        sys.exit(3)
    refused = time.monotonic()
    tell("refused", f"{refused - start:.2f}")
    tell("words", refusal)
    card = Card()
    start = typed(app, right)
    tell("again", f"{start - refused:.2f}")
    see(app, net, card, start)


def watch(app, net, seconds):
    card = Card()
    start = time.monotonic()
    tell("watching", "yes")
    see(app, net, card, start, float(seconds))


def home_switch(app):
    return find(app, "Home network", Atspi.Role.SWITCH)


def shows(app):
    at = home_switch(app)
    if at is None:      # it may just be drawn anew
        time.sleep(0.1)
        at = home_switch(app)
    return "gone" if at is None else "on" if is_on(at, Atspi.StateType.CHECKED) else "off"


def usable(app):
    at = home_switch(app)
    return at if at and is_on(at, Atspi.StateType.SENSITIVE) else None


def home(app, uuid, seconds):
    seconds, saved = float(seconds), []

    def ask_what_is_saved():
        while not saved and time.monotonic() - start < seconds:
            zone = subprocess.run(["nmcli", "-g", "connection.zone", "connection", "show", "uuid", uuid], capture_output=True, text=True).stdout
            if zone.strip() == "nizho-home":
                saved.append(time.monotonic() - start)
            time.sleep(0.1)

    ready = need("a Home network switch that can be used", until(20, lambda: usable(app)))
    tell("before", shows(app))
    press(ready)
    start, last, on, off_again, again, looks, free, said = time.monotonic(), None, None, 0, False, 0, None, False
    threading.Thread(target=ask_what_is_saved, daemon=True).start()
    while (now := time.monotonic() - start) < seconds:
        shown = shows(app)
        looks += 1
        if shown != last:
            tell("shown", f"{shown} at {now:.2f} s")
            last = shown
            if shown == "on" and on is None:
                on = now
                tell("on", f"{now:.2f}")
            elif on is not None and shown != "on":
                off_again += 1
        if not said and free is None and "Saving." in words_in(app):
            said = True
            tell("said", "Saving.")
        if free is None and on is not None and usable(app):
            free = now
            tell("free", f"{now:.2f}")
        if not again and now > seconds / 3:
            button = find(app, AGAIN)
            if button and is_on(button, Atspi.StateType.SENSITIVE):
                press(button)
                again = True
                tell("looked", f"{now:.0f}")
        time.sleep(0.1)
    if saved:
        tell("saved", f"{saved[0]:.2f}")
    tell("off_again", off_again)
    tell("looks", looks)
    tell("last", last)


def refused(app):
    """The home switch is pressed and the change is not allowed."""
    ready = need("a Home network switch that can be used", until(20, lambda: usable(app)))
    tell("before", shows(app))
    press(ready)
    until(1, lambda: not usable(app))
    need("an end of the saving", until(30, lambda: usable(app)))
    tell("after", shows(app))
    # A row's own name holds all its words; the sentence alone is the shortest.
    tell("why", min((w for w in words_in(app) if "othing changed" in w or "othing was changed" in w), key=len, default=""))


what, *rest = sys.argv[1:]
app = need("the Wi-Fi page of Settings", until(30, window))
{"page": lambda app: tell("page", "yes"), "open": opened, "join": join, "twice": twice, "watch": watch, "home": home, "refused": refused, "says": says}[what](app, *rest)
PY
chmod 644 "$DRIVER"

head_ "Set-up: two pretend Wi-Fi cards, one of them the router"
info "the image" "$(bootc status --format=json 2>/dev/null | python3 -c 'import json, sys; b = json.load(sys.stdin)["status"]["booted"]["image"]; print(b["image"]["image"], b["imageDigest"])' 2>/dev/null)"
as_user python3 -I -c 'import gi; gi.require_version("Atspi", "2.0"); from gi.repository import Atspi' || { fail "the accessibility library for python is not in this image"; exit 1; }
: > /run/nzh-join-pids
modprobe mac80211_hwsim radios=2 || { fail "mac80211_hwsim could not be loaded"; exit 1; }
wait_for 15 test -d /sys/class/net/$AP_IF/phy80211 || { fail "no $AP_IF after loading mac80211_hwsim"; exit 1; }
ip netns add $AP_NS
iw phy "$(cat /sys/class/net/$AP_IF/phy80211/name)" set netns name $AP_NS || { fail "could not move $AP_IF into $AP_NS"; exit 1; }
in_ns ip link set lo up; in_ns ip link set $AP_IF up
printf 'network={\n ssid="%s"\n mode=2\n frequency=2437\n key_mgmt=WPA-PSK\n proto=RSN\n pairwise=CCMP\n psk="%s"\n}\n' "$NET" "$PSK" > /run/nzh-join-ap.conf
in_ns wpa_supplicant -B -i$AP_IF -c /run/nzh-join-ap.conf -P /run/nzh-join-ap.pid >/dev/null 2>&1
wait_for 5 test -s /run/nzh-join-ap.pid && cat /run/nzh-join-ap.pid >> /run/nzh-join-pids
in_ns ip addr replace $ROUTER.1/24 dev $AP_IF
in_ns dnsmasq --no-daemon --conf-file=/dev/null --port=0 --interface=$AP_IF --bind-interfaces \
    --dhcp-leasefile=/run/nzh-join.leases --dhcp-range=$ROUTER.50,$ROUTER.150,10m >/run/nzh-join-dhcp.log 2>&1 &
echo $! >> /run/nzh-join-pids
# A web server that takes the question whether the internet is there, and never answers it.
in_ns python3 -I -c '
import socket, sys
s = socket.create_server((sys.argv[1], 80)); held = []
while True:
    held.append(s.accept()[0]); print("asked", flush=True)' $ROUTER.1 >/run/nzh-join-asked.log 2>&1 &
echo $! >> /run/nzh-join-pids
# What the question for an administrator's password would answer for USER, until this ends: YES or NO.
password_says() {
    printf 'polkit.addRule(function(action, subject) {\n    if (action.id == "org.nizho.home-network" && subject.user == "%s") return polkit.Result.%s;\n});\n' "$WHO" "$1" > "$RULE"
    chmod 644 "$RULE"; sleep 3
}
A11Y=$(as_user busctl --user get-property org.a11y.Bus /org/a11y/bus org.a11y.Status IsEnabled 2>/dev/null)
as_user busctl --user set-property org.a11y.Bus /org/a11y/bus org.a11y.Status IsEnabled b true >/dev/null 2>&1
in_the_air() { nmcli device wifi rescan ifname $WL >/dev/null 2>&1; nmcli -g SSID device wifi list ifname $WL 2>/dev/null | grep -qx "$NET"; }
wait_for 30 in_the_air && pass "the made-up network is in the air" || { fail "the made-up network cannot be seen" "$(nmcli device)"; exit 1; }
as_user systemd-run --user --quiet --collect --unit="$APP" nizho-settings-gtk --page Wi-Fi || { fail "Settings did not start"; exit 1; }
OUT=$(drive page); [ "$(field page "$OUT")" = yes ] && pass "Settings is open on its Wi-Fi page" || { fail "the Wi-Fi page of Settings could not be read" "$OUT" "$(as_user journalctl --user -u "$APP" -n 3 --no-pager 2>/dev/null)"; exit 1; }
modprobe uinput 2>/dev/null; python3 -I /run/nzh-join-keyboard.py 2>/run/nzh-join-keyboard.log & echo $! >> /run/nzh-join-pids
sleep 2; [ -s /run/nzh-join-keyboard.log ] && fail "the made-up keyboard could not be made" "$(tail -1 /run/nzh-join-keyboard.log)"

head_ "The right password (1)"
to_the_front; OUT=$(drive join "$NET" "$PSK"); judge "$OUT" "right password"
wait_for 10 one_ours && pass "one saved network" || fail "$(ours | grep -c .) saved networks of that name instead of one"
# The made-up router leads nowhere, and the VM's cable does: this is about the one network, not the computer.
NONE="Connected, but no internet was found."
nm_says() { busctl get-property org.freedesktop.NetworkManager /org/freedesktop/NetworkManager org.freedesktop.NetworkManager "$1" 2>/dev/null; }
if [ "$(nm_says ConnectivityCheckEnabled)" = "b true" ]; then
    OUT=$(drive says "$NET" "$NONE" 90)
    [ -n "$(field after "$OUT")" ] && pass "then, $(field after "$OUT") s later, that it has no internet" "$NONE" "the whole computer meanwhile: Connectivity $(nm_says Connectivity) (4: online, by the cable)" || fail "it does not say that the network has no internet" "$OUT"
else skip "NetworkManager does not look for the internet on this image, so \"no internet\" cannot be said"; fi
forget; wait_for 20 card_free || info "the card was not free after the network was removed"

head_ "A wrong password, then the right one within 2 seconds (2)"
to_the_front; OUT=$(drive twice "$NET" "$WRONG" "$PSK")
if [ -n "$(field refused "$OUT")" ]; then
    pass "the wrong password was refused after $(field refused "$OUT") s" "$(field words "$OUT")"
    quick "$(field again "$OUT")" && pass "the right one was given $(field again "$OUT") s later" || fail "the right one could not be given within $LIMIT s" "$OUT"
    judge "$OUT" "right after wrong"
else fail "the wrong password was not refused in words" "$OUT"; fi
wait_for 10 one_ours && pass "one saved network" || fail "$(ours | grep -c .) saved networks of that name instead of one"
ID=$(ours | head -1); GOT=$(saved_password "$ID")
if [ "$GOT" = right ]; then pass "it has the right password"
else
    # Failed once in six runs on 28 December, and the check did not say what it had read.
    IN_FILE=$(password_in_file "$ID"); sleep 2
    fail "the saved network does not have the right password" "read: $GOT; in its file: $IN_FILE" "2 s later: $(saved_password "$(ours | head -1)"); in its file: $(password_in_file "$ID")" "networks of that name: $(ours | grep -c .)"
fi
forget; wait_for 20 card_free || info "the card was not free after the network was removed"

head_ "The check for the internet hangs (3)"
printf '[connectivity]\nenabled=true\nuri=http://%s.1/nzh-join\ninterval=300\n' $ROUTER > "$CONF"
nmcli general reload conf >/dev/null 2>&1
( wait_for 60 card_up; T0=$(date +%s%N); nmcli networking connectivity check >/run/nzh-join-check 2>&1; echo $(( ($(date +%s%N) - T0) / 1000000 )) >> /run/nzh-join-check ) & CHECKER=$!
to_the_front; OUT=$(drive join "$NET" "$PSK"); judge "$OUT" "slow check"
wait $CHECKER
TOOK=$(tail -1 /run/nzh-join-check)
grep -q asked /run/nzh-join-asked.log && [ "${TOOK:-0}" -ge 5000 ] && pass "the check really hung: it took $TOOK ms" || fail "the check did not hang (it took ${TOOK:-?} ms), so this shows nothing about a slow one" "$(cat /run/nzh-join-asked.log)"

head_ "Another program joins while Settings is open (4)"
# Its details stay open from here on: the next part uses the switch in them.
leave() { nmcli device disconnect $WL >/dev/null 2>&1; wait_for 20 card_free || info "the card was not free"; }
follow() { # what, seconds to wait, command that joins...
    local what=$1 secs=$2 _; shift 2
    : > /run/nzh-join-watch
    drive watch "$NET" "$secs" > /run/nzh-join-watch & WATCHER=$!
    for _ in $(seq 150); do grep -q '^watching\|^missing' /run/nzh-join-watch && break; sleep 0.2; done
    "$@"
    wait $WATCHER; WATCHER=
    judge "$(cat /run/nzh-join-watch)" "$what"
}
UUID=$(ours | head -1)
by_hand() { say "      NOW: open Wi-Fi in the top bar and join $NET (saved, no password needed). Leave Settings open."; }
if [ "$BAR" = 1 ]; then leave; follow "joined in the top bar" 120 by_hand
else skip "the top bar's own list was not used: run with -b and join there by hand"; fi
leave
OUT=$(drive open "$NET"); [ -z "$OUT" ] || fail "the details of $NET could not be opened" "$OUT"
follow "joined by nmcli as $WHO" 90 at_screen nmcli --wait 30 connection up uuid "$UUID"

head_ "The Home network switch, on and read for $WATCH seconds (5)"
helper_says() { /usr/libexec/nizho-home-network list | awk -F'\t' -v u="$UUID" '$1 == u { print $3 }'; }
[ "$(helper_says)" = no ] || info "the network was home before the switch was used"
password_says NO
OUT=$(drive refused)
if [ "$(field before "$OUT")" = off ] && [ "$(field after "$OUT")" = off ] && [ "$(helper_says)" = no ]; then pass "not allowed: the switch is off again, and nothing was saved"; else fail "not allowed: the switch does not show what is saved" "$OUT" "saved: $(helper_says)"; fi
[ -n "$(field why "$OUT")" ] && pass "and the page says why" "$(field why "$OUT")" || fail "and the page does not say why" "$OUT"
password_says YES
OUT=$(drive home "$UUID" "$WATCH")
if [ -z "$(field looks "$OUT")" ]; then fail "the switch could not be used" "$OUT"
else
    [ "$(field before "$OUT")" = off ] && pass "it showed off before" || fail "it did not show off before" "$OUT"
    # The switch takes a moment to slide over; it must not wait there for the change to be saved.
    if [ -n "$(field on "$OUT")" ] && awk -v a="$(field on "$OUT")" 'BEGIN { exit !(a < 0.6) }'; then pass "it showed on $(field on "$OUT") s after it was pressed"; else fail "it did not show on at once" "$OUT"; fi
    if [ "$(field off_again "$OUT")" = 0 ] && [ "$(field last "$OUT")" = on ]; then pass "and it stayed on, also while it was saved ($(field looks "$OUT") looks in $WATCH s)"; else fail "it did not stay on" "$OUT"; fi
    [ "$(field said "$OUT")" = "Saving." ] && pass "the page said Saving, and the switch could be used again after $(field free "$OUT") s" || info "Saving was not seen: it can be over between two looks" "$OUT"
    [ -n "$(field looked "$OUT")" ] && pass "also while networks were looked for again, at $(field looked "$OUT") s" || fail "\"Look for networks again\" could not be pressed" "$OUT"
fi
# As USER, who has no administrator rights here: the page reads the firewall's zone that way.
counts=$(as_user /usr/libexec/nizho-home-network list | awk -F'\t' -v u="$UUID" '$1 == u { print $6 }')
[ "$counts" = home ] && pass "and the firewall counts the running connection as home, as the page reads it" || fail "the page would read another zone" "counts as: $counts"
[ "$(helper_says)" = yes ] && pass "the saved network is home" || fail "the saved network is not home"
[ "$(firewall-cmd --get-zone-of-interface=$WL 2>/dev/null)" = nizho-home ] && pass "the card is in the firewall zone nizho-home" || fail "the card is in another firewall zone" "$(firewall-cmd --get-zone-of-interface=$WL 2>&1)"

[ "$FAILN" = 0 ] && [ "$SKIPN" = 0 ]
