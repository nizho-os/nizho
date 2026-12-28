#!/usr/bin/env bash
# Run INSIDE a booted Nizho test VM, as root, with a test account signed in at the VM's screen:
#     sudo bash vm-test-firefox.sh -u USER [PART ...]
#
# NEVER run this on a real computer: it moves the account's Downloads folder away and back, mounts
# made-up drives, holds back the desktop's portal and changes one setting in the account's Firefox.
# Close Firefox first, and take a snapshot of the VM: a run that is killed (kill -9) cleans nothing up.
#
# Parts, each can be started on its own by name; without a name all of them run except the two
# "dns" ones (about 8 minutes):
#   scope      what the browser's sandbox is offered by the screen server, and its unit            1 min
#   links      terminal and LibreOffice links: no app of the image has them, the desktop asks       1 min
#   answers    camera and screen answers are forgotten when the last Firefox closes                 1 min
#   pages      a page with and without a proxy; a link with ${HOME} in it; a new profile and Merino 2 min
#   downloads  a linked Downloads folder: drives, a stick, the home folder, everything refused      2 min
#   slow       a portal that needs 9 seconds, and one that does not answer                          1 min
#   dns-before / dns-after   Firefox's own DNS stays chosen: run the first, restart the VM or
#              update it, sign in, run the second. It puts the setting back.
#
# Each check prints PASS, FAIL, SKIP or INFO; the exit code is non-zero if a check failed or was
# skipped. At the end comes the list of what needs a person, with what to look for.

# The sentences have curly quotes, and "a && pass || fail" is meant: pass never fails.
# shellcheck disable=SC1111,SC1112,SC2015
set -u
APP=org.nizho.SandboxedFirefox
STORE='org.freedesktop.impl.portal.PermissionStore /org/freedesktop/impl/portal/PermissionStore org.freedesktop.impl.portal.PermissionStore'
KEEP=/var/lib/nzh-ff-dns        # what dns-after needs
PASSN=0; FAILN=0; SKIPN=0; UNITS=0; UNIT=''; LOOPS=(); SERVER=''; MONITOR=''; MOVED=''; TMP=''
WHO=''
if [ "${1:-}" = -u ]; then WHO=${2:-}; shift; [ $# -eq 0 ] || shift; fi
[ $# -gt 0 ] || set -- scope links answers pages downloads slow

say()  { printf '%s\n' "$*"; }
pass() { PASSN=$((PASSN+1)); say "PASS  $1"; shift; for l in "$@"; do say "        $l"; done; }
fail() { FAILN=$((FAILN+1)); say "FAIL  $1"; shift; for l in "$@"; do say "        $l"; done; }
skip() { SKIPN=$((SKIPN+1)); say "SKIP  $1"; shift; for l in "$@"; do say "        $l"; done; }
info() { say "INFO  $1"; shift; for l in "$@"; do say "        $l"; done; }
head_() { say ""; say "== $* =="; }
check() { local what=$1; shift; if "$@"; then pass "$what"; else fail "$what"; fi; }

# Runs a command in the person's session and waits for it; and the same without waiting, as the dock does.
as_user() { systemd-run -q --wait --pipe --collect --user -M "$WHO@" "$@" 2>&1; }
start()   { UNITS=$((UNITS+1)); UNIT="nzh-ff-$$-$UNITS"; systemd-run -q --collect --user -M "$WHO@" --unit="$UNIT" "$@" 2>/dev/null; }
stop()    { systemctl --user -M "$WHO@" stop "$1" 2>/dev/null; wait_for 20 unit_gone "$1"; }
unit_gone() { ! systemctl --user -M "$WHO@" -q is-active "$1.service"; }
wait_for() { local n=$1 _; shift; for _ in $(seq $((n*2))); do "$@" && return 0; sleep 0.5; done; return 1; }
scopes()  { systemctl --user -M "$WHO@" list-units --plain --no-legend 'app-flatpak-org.nizho*' 2>/dev/null | grep -vc 'Check-'; }
scopes_are() { [ "$(scopes)" = "$1" ]; }
log_of()  { journalctl -q --no-pager -o cat _UID="$ID" _SYSTEMD_USER_UNIT="$1.service" 2>/dev/null; }
refusals() { ausearch -m avc -ts recent 2>/dev/null | grep -E 'bwrap|firefox|xdg-dbus-proxy' | head -5; }

# --- the message window ---
dialog()     { pgrep -u "$ID" -x kdialog | head -1; }
dialog_up()  { [ -n "$(dialog)" ]; }
no_dialog()  { ! dialog_up; }
# The first sentence of the window whose arguments (one in a line) come in, without the marks for bold.
first_sentence() { sed -n 's/^<b>\(.*\)<\/b><br><br>.*/\1/p;s/^<b>\(.*\)<\/b>$/\1/p' | head -1; }
close_dialog() { local p; p=$(dialog); [ -z "$p" ] || kill "$p"; wait_for 5 no_dialog; }
# window WHAT SENTENCE [ARG...]: Firefox from the dock shows a window that starts with this sentence.
window() {
    local what=$1 want=$2 got; shift 2
    start firefox "$@"
    if ! wait_for 40 dialog_up; then fail "$what: no window came" "$(log_of "$UNIT")"; stop "$UNIT"; return 1; fi
    got=$(tr '\0' '\n' < "/proc/$(dialog)/cmdline" | first_sentence)
    if [ "$got" = "$want" ]; then pass "$what: the window says so"; else fail "$what: other words" "wanted: $want" "got:    $got"; fi
}
# refused WHAT CODE SENTENCE: the window, no Firefox after it, and a log line with the code and without a path.
refused() {
    local what=$1 code=$2 sentence=$3 log
    window "$what" "Firefox can’t open because $sentence" || return
    close_dialog; wait_for 10 unit_gone "$UNIT"
    check "$what: Firefox does not open" scopes_are 0
    log=$(log_of "$UNIT")
    if ! grep -qF "was not used ($code)" <<<"$log"; then fail "$what: the log lacks the code ($code)" "$log"
    elif grep -q "$HOMEDIR\|/mnt/\|/run/media/" <<<"$log"; then fail "$what: the log names a folder" "$log"
    else pass "$what: the log has the code and no folder"; fi
}

# --- a web server on this computer that writes down what it was asked; it is also the proxy ---
serve() {
    cat > "$TMP/server.py" <<'PY'
import http.server, sys
class H(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        with open(sys.argv[1], 'a') as log: log.write(self.path + '\n')
        self.send_response(200); self.send_header('Content-Type', 'text/html'); self.end_headers(); self.wfile.write(b'<title>nzh</title>ok')
    def log_message(self, *a): pass
s = http.server.ThreadingHTTPServer(('127.0.0.1', 0), H)
with open(sys.argv[2], 'w') as f: f.write(str(s.server_port) + '\n')
s.serve_forever()
PY
    : > "$TMP/asked"; rm -f "$TMP/port"
    python3 -I "$TMP/server.py" "$TMP/asked" "$TMP/port" & SERVER=$!
    wait_for 10 test -s "$TMP/port" && PORT=$(cat "$TMP/port")
}
asked() { grep -qF -- "$1" "$TMP/asked"; }
# The names this computer's resolver was asked for.
watch_names() { resolvectl monitor > "$TMP/names" 2>/dev/null & MONITOR=$!; sleep 2; }
stop_names()  { [ -z "$MONITOR" ] || kill "$MONITOR" 2>/dev/null; MONITOR=''; }
looked_up()   { grep -qi -- "$1" "$TMP/names"; }

clean_up() {
    trap - EXIT
    close_dialog
    local n u l
    for n in $(seq 1 "$UNITS"); do u="nzh-ff-$$-$n"; unit_gone "$u" || stop "$u"; done
    [ -z "$SERVER" ] || kill "$SERVER" 2>/dev/null
    stop_names
    hold_portal off
    if [ -n "$MOVED" ]; then
        if [ -L "$HOMEDIR/Downloads" ]; then rm -f "$HOMEDIR/Downloads"; else rmdir "$HOMEDIR/Downloads" 2>/dev/null; fi
        mv -T "$HOMEDIR/nzh-downloads-kept" "$HOMEDIR/Downloads" || say "the old Downloads folder is $HOMEDIR/nzh-downloads-kept"
        rm -f "$LIST"; [ ! -f "$TMP/list" ] || mv "$TMP/list" "$LIST"
    fi
    rm -rf "$HOMEDIR/nzh-files" "$HOMEDIR/nzh-documents"
    for l in /mnt/nzh-data /mnt/nzh-win "/run/media/$WHO/NZH"; do umount "$l" 2>/dev/null; rmdir "$l" 2>/dev/null; done
    rmdir "/run/media/$WHO" 2>/dev/null
    for l in "${LOOPS[@]}"; do losetup -d "$l" 2>/dev/null; done
    [ -z "$TMP" ] || rm -rf "$TMP"
    sum_up
}
sum_up() {
    say ""; say "$PASSN passed, $FAILN failed, $SKIPN skipped"
    eyes
    [ "$FAILN" = 0 ] && [ "$SKIPN" = 0 ]; exit
}
eyes() {
    cat <<'TXT'

== For a person ==
 1. Click Firefox in the dock, twice and fast: one Firefox, no "already running" message.
 2. Share one window (https://webrtc.github.io/samples/src/content/getusermedia/getdisplaymedia/). The desktop's own
    list comes and calls the asker Firefox. Move another window over the shared one: it is not in the picture. The
    screen dot comes, and goes after Stop. The same with a whole screen, and with two screens.
 3. Play a song in one tab and share the screen from another: the title leaves Crest and the quick settings, and
    comes back after the share.
 4. Say no in Firefox, then no in the desktop's window: nothing is shared, and the next try asks again.
 5. Camera (sudo modprobe vivid n_devs=1 node_types=0x1, or a laptop with one):
    https://webrtc.github.io/samples/src/content/getusermedia/gum/ asks twice, first Firefox, then the desktop: "Allow
    Firefox to Use the Camera?". The camera dot comes; note the name it gives. Reload: only Firefox asks. Close Firefox
    and start it again: both ask. A running picture stays for a minute and when a link is opened from another app.
 6. Say no to the desktop while a private session is open, close only the normal Firefox, start it: the desktop asks.
 7. A mailto: link: Firefox asks, then the mail app opens. Give ssh: to an app of your own and open an ssh: link five
    times: the desktop asks five times. A sign-in of VS Code through the browser comes back to VS Code.
 8. In Firefox: copy, paste and Tamil typing. Upload a file from Downloads in a private window.
 9. The windows and the notification of this run, in light and dark: Firefox's icon, whole sentences, nothing cut off.
10. A real stick: link Downloads to a folder on it, take it out, start Firefox: the window names the stick. Eject it in
    Files right after closing Firefox: it works.
11. Settings of Firefox, Privacy & Security, DNS over HTTPS: off, and it can be changed.
TXT
}

# ---------------------------------------------------------------- scope
part_scope() {
    head_ "scope: what the browser is offered"
    local list="$HOMEDIR/Downloads/nzh-wayland.py" plain inside risky='fake_input data_control plasma_window_management zkde_screencast' name seen=0
    [ -d "$HOMEDIR/Downloads" ] || { skip "scope: there is no Downloads folder"; return; }
    cat > "$list" <<'PY'
import os, socket, struct
p = os.path.join(os.environ["XDG_RUNTIME_DIR"], os.environ.get("WAYLAND_DISPLAY", "wayland-0"))
s = socket.socket(socket.AF_UNIX); s.settimeout(5); s.connect(p)
s.sendall(struct.pack("<IHHI", 1, 1, 12, 2) + struct.pack("<IHHI", 1, 0, 12, 3))
buf, done = b"", False
while not done:
    data = s.recv(65536)
    if not data: break
    buf += data
    while len(buf) >= 8:
        obj, op, size = struct.unpack("<IHH", buf[:8])
        if len(buf) < size: break
        body, buf = buf[8:size], buf[size:]
        if obj == 2 and op == 0: print("offer", body[8:8 + struct.unpack("<I", body[4:8])[0] - 1].decode())
        elif obj == 3: done = True
PY
    chmod 644 "$list"
    plain=$(as_user python3 -I "$list")
    inside=$(as_user firefox --shell -c 'python3 -I ~/Downloads/nzh-wayland.py')
    rm -f "$list"
    if ! grep -q '^offer wl_compositor' <<<"$inside"; then fail "the list could not be read in the sandbox" "$inside"; return; fi
    for name in $risky; do
        if ! grep -q "^offer .*$name" <<<"$plain"; then info "$name: this desktop does not offer it to a plain program either"; continue; fi
        seen=$((seen+1))
        if grep -q "^offer .*$name" <<<"$inside"; then fail "$name is offered to the browser"; else pass "$name is not offered to the browser"; fi
    done
    [ "$seen" -gt 0 ] || skip "a plain program was offered none of the four, so this proves nothing"
    start firefox about:blank
    check "the browser has a unit of its own, app-flatpak-*" wait_for 30 scopes_are 1
    stop "$UNIT"
}

# ---------------------------------------------------------------- links
part_links() {
    head_ "links: terminal and LibreOffice links"
    local name what table
    for name in ssh telnet rlogin vnd.libreoffice.command vnd.libreoffice.cmis vnd.sun.star.webdav vnd.sun.star.webdavs; do
        what=$(as_user gio mime "x-scheme-handler/$name")
        if grep -qi 'default.*desktop' <<<"$what"; then fail "$name: has an app" "$what"; else pass "$name: no app"; fi
        if grep -qs "x-scheme-handler/$name=." /etc/xdg/kde-mimeapps.list /usr/share/applications/kde-mimeapps.list; then fail "$name: kde-mimeapps.list names an app"; fi
    done
    as_user firefox --shell -c true >/dev/null
    table=$(as_user flatpak permissions desktop-used-apps)
    for name in ssh telnet rlogin vnd.libreoffice.command vnd.libreoffice.cmis vnd.sun.star.webdav vnd.sun.star.webdavs; do
        # The last number: ask until the same app was picked this many times.
        if grep "x-scheme-handler/${name}[[:space:]]" <<<"$table" | grep "${APP}[[:space:]]" | grep -q 2147483647; then pass "$name: the desktop is told to ask every time"
        else fail "$name: the desktop is not told to ask every time" "$table"; fi
    done
}

# ---------------------------------------------------------------- answers
# shellcheck disable=SC2086  # STORE is three words
stored()     { as_user busctl --user call $STORE GetPermission sss devices camera "$1" | grep -q "\"$2\""; }
not_stored() { ! stored "$@"; }
# shellcheck disable=SC2086
store()      { as_user busctl --user call $STORE SetPermission sbssas devices true camera "$1" 1 "$2" >/dev/null; }
part_answers() {
    head_ "answers: the desktop forgets what it was told"
    local first second
    store "$APP" yes
    check "a stored answer can be read" stored "$APP" yes
    start firefox about:blank; first=$UNIT
    wait_for 30 scopes_are 1 || { fail "Firefox did not start" "$(log_of "$first")"; return; }
    check "an old yes is gone after a start" not_stored "$APP" yes
    store "$APP" yes
    start firefox --private-session about:blank; second=$UNIT
    wait_for 30 scopes_are 2 || fail "the private session did not start" "$(log_of "$second")"
    check "a start next to it leaves the yes" stored "$APP" yes
    stop "$first"
    check "a yes stays while another Firefox runs" stored "$APP" yes
    stop "$second"
    check "it is gone after the last one closed" not_stored "$APP" yes
    start firefox about:blank; first=$UNIT; wait_for 30 scopes_are 1
    store "$APP" no
    start firefox --private-session about:blank; second=$UNIT; wait_for 30 scopes_are 2
    stop "$first"
    check "a no is gone once its Firefox closed, with a private session open" not_stored "$APP" no
    stop "$second"
    start firefox about:blank; first=$UNIT; wait_for 30 scopes_are 1
    store "$APP" yes
    systemctl --user -M "$WHO@" kill -s KILL "$first" 2>/dev/null; wait_for 20 scopes_are 0
    check "after kill -9 the yes is still there" stored "$APP" yes
    as_user firefox --shell -c true >/dev/null
    check "and the next start removes it" not_stored "$APP" yes
}

# ---------------------------------------------------------------- pages
part_pages() {
    head_ "pages: proxy, links and Merino"
    local mark="nzh$$" name="Downloads/nzh-profile-$$" dir portal='' line
    dir="$HOMEDIR/$name"
    [ -d "$HOMEDIR/Downloads" ] || { skip "pages: there is no Downloads folder"; return; }
    serve || { fail "the test web server did not start"; return; }
    start firefox --private-session --headless "http://127.0.0.1:$PORT/$mark-plain"
    check "a page opens without a proxy" wait_for 40 asked "/$mark-plain"
    stop "$UNIT"
    # A profile of its own in Downloads, the one folder the sandbox shows.
    install -d -o "$ID" -g "$GID" -m 700 "$dir"
    printf 'user_pref("dom.security.https_first", false);\nuser_pref("network.proxy.type", 1);\nuser_pref("network.proxy.http", "127.0.0.1");\nuser_pref("network.proxy.http_port", %s);\n' "$PORT" > "$dir/user.js"
    chown "$ID:$GID" "$dir/user.js"
    start firefox --private-session --headless --profile "$HOMENAME/$name" "http://$mark.invalid/$mark-proxy"
    check "a page opens through a proxy set in Firefox" wait_for 40 asked "http://$mark.invalid/$mark-proxy"
    stop "$UNIT"; rm -rf "$dir"

    start firefox about:blank; portal=$UNIT
    if wait_for 30 scopes_are 1; then
        sleep 5
        # As an app would hand it over: to the Firefox that is open. The dollar signs belong to the link.
        # shellcheck disable=SC2016
        start firefox "http://127.0.0.1:$PORT/$mark-link?q=\${HOME}&r=\$HOME"
        if wait_for 40 asked "/$mark-link"; then
            line=$(grep -F "/$mark-link" "$TMP/asked" | head -1)
            if grep -qE 'q=(\$|%24)(\{|%7B)HOME(\}|%7D)&r=(\$|%24)HOME$' <<<"$line"; then pass "a link with \${HOME} in it arrives unchanged"; else fail "the link was changed" "$line"; fi
            check "it went to the Firefox that was open" scopes_are 1
        else fail "the link did not arrive"; fi
    else fail "Firefox did not start" "$(log_of "$portal")"; fi
    stop "$portal"

    if ! getent ahosts example.org >/dev/null; then skip "a new profile and Merino: the VM is offline"; return; fi
    watch_names
    start firefox --private-session "http://example.org/"
    if ! wait_for 40 looked_up 'example\.org'; then skip "a new profile and Merino: the resolver shows no lookups of Firefox, so this proves nothing"
    else sleep 60; if looked_up merino; then fail "a new profile asked for Merino" "$(grep -i merino "$TMP/names" | head -3)"; else pass "a new profile did not look up Merino in its first minute"; fi; fi
    stop "$UNIT"; stop_names
}

# ---------------------------------------------------------------- downloads
notices() { grep -c 'Member=Notify$' "$TMP/bus" 2>/dev/null; }
# disk KIND PLACE OPTIONS: a made-up drive
disk() {
    local kind=$1 place=$2 file dev; file="$TMP/$kind-$RANDOM.img"; shift 2
    command -v "mkfs.$kind" >/dev/null || return 1
    truncate -s 64M "$file" && "mkfs.$kind" "$file" >/dev/null 2>&1 && dev=$(losetup -f --show "$file") || return 1
    LOOPS+=("$dev"); mkdir -p "$place" && mount "$@" "$dev" "$place"
}
point() { ln -sfn "$1" "$HOMEDIR/Downloads"; chown -h "$ID:$GID" "$HOMEDIR/Downloads"; }
own()   { install -d -o "$ID" -g "$GID" "$@"; }
# lands WHAT FOLDER [ARG...]: what the browser's sandbox saves in Downloads is in this folder
lands() {
    local what=$1 folder=$2 out; shift 2
    out=$(as_user firefox "$@" --shell -c 'echo saved > ~/Downloads/nzh-saved')
    if [ -f "$folder/nzh-saved" ]; then pass "$what: a saved file is in the folder"; else fail "$what: the file is not there" "$out"; fi
    rm -f "$folder/nzh-saved"
}
part_downloads() {
    head_ "downloads: a linked Downloads folder"
    local files="$HOMEDIR/nzh-files" bus media up
    if [ ! -e "$HOMEDIR/Downloads" ] || [ -e "$HOMEDIR/nzh-downloads-kept" ]; then skip "downloads: no Downloads folder, or nzh-downloads-kept from an earlier run"; return; fi
    LIST="$HOMEDIR/.local/state/nizho/firefox-downloads"
    mv -T "$HOMEDIR/Downloads" "$HOMEDIR/nzh-downloads-kept" || return; MOVED=1
    [ ! -f "$LIST" ] || mv "$LIST" "$TMP/list"

    if disk ext4 /mnt/nzh-data; then
        own /mnt/nzh-data/Downloads; point /mnt/nzh-data/Downloads
        start busctl --user monitor --match "interface='org.freedesktop.Notifications',member='Notify'"; bus=$UNIT; sleep 2
        start firefox about:blank
        if wait_for 30 scopes_are 1; then
            pass "second disk: Firefox opens"
            if umount /mnt/nzh-data 2>/dev/null; then fail "the drive could be taken away from under Firefox"; mount "${LOOPS[-1]}" /mnt/nzh-data; else pass "the drive is in use while Firefox runs"; fi
        else fail "second disk: Firefox does not open" "$(log_of "$UNIT")"; fi
        stop "$UNIT"
        start firefox about:blank; wait_for 30 scopes_are 1; stop "$UNIT"
        stop "$bus"; log_of "$bus" | tr -s ' ' '\n' > "$TMP/bus"
        if [ "$(notices)" = 1 ]; then pass "two starts, one notification"; else fail "two starts, $(notices) notifications"; fi
        lands "second disk" /mnt/nzh-data/Downloads
        lands "second disk, private session" /mnt/nzh-data/Downloads --private-session
        check "the drive can be taken away right after Firefox closed" umount /mnt/nzh-data
        refused "drive not there" 'drive not there' 'your Downloads folder is on a drive that isn’t available.'
        mount "${LOOPS[-1]}" /mnt/nzh-data; lands "the drive is back" /mnt/nzh-data/Downloads
        point /mnt/nzh-data; refused "a whole drive" 'whole drive' 'your Downloads link leads to a whole drive.'
        umount /mnt/nzh-data
    else skip "second disk: a test drive could not be made"; fi

    media="/run/media/$WHO/NZH"
    if disk ext4 "$media"; then
        setfacl -m "u:$ID:rx" "/run/media/$WHO" 2>/dev/null
        own "$media/dl"; point "$media/dl"; lands "a stick" "$media/dl"
        umount "$media"; rmdir "$media"
        refused "a stick that was taken out" 'drive not there' 'your Downloads folder is on a drive that isn’t available.'
    else skip "a stick: a test drive could not be made"; fi

    if disk exfat /mnt/nzh-win || disk vfat /mnt/nzh-win; then
        mkdir -p /mnt/nzh-win/dl; point /mnt/nzh-win/dl
        refused "a Windows drive without an owner" 'other user' 'the folder your Downloads link leads to belongs to another user.'
        umount /mnt/nzh-win; mount -o "uid=$ID" "${LOOPS[-1]}" /mnt/nzh-win
        lands "a Windows drive with uid=" /mnt/nzh-win/dl; umount /mnt/nzh-win
    else skip "a Windows drive: exFAT and FAT drives can't be made here"; fi

    own "$files" "$files/dl"
    for up in /home /var/home; do
        [ ! "$up/$WHO" -ef "$HOMEDIR" ] || { point "$up/$WHO/nzh-files/dl"; lands "the home folder as $up" "$files/dl"; }
    done
    point nzh-files/dl; lands "a short link" "$files/dl"

    own "$HOMEDIR/nzh-documents"; ln -sfn "$HOMEDIR/nzh-documents" "$files/dl/new"; chmod 555 "$files/dl"
    point "$files/dl/new"; refused "a link the browser could have left" 'second link' 'your Downloads link goes through a second link.'
    chmod 755 "$files/dl"; rm -f "$files/dl/new"
    own "$files/git" "$files/git/.git"; point nzh-files/git; refused "a Git project" 'code project' 'your Downloads link leads to a code project.'
    [ -d "$HOMEDIR/.config" ] && { point .config; refused "a hidden folder" 'hidden folder' 'your Downloads link leads to a hidden folder.'; }
    point .; refused "the home folder" 'home folder' 'your Downloads link would show it your whole home folder.'
    point /etc; refused "a system folder" 'other place' 'your Downloads link leads outside your home folder and your drives.'

    rm -f "$HOMEDIR/Downloads"; own "$HOMEDIR/Downloads"; lands "a normal folder" "$HOMEDIR/Downloads"
    if [ "$(getenforce 2>/dev/null)" != Enforcing ]; then skip "SELinux is not enforcing, so its refusals say nothing"
    elif ! command -v ausearch >/dev/null; then skip "SELinux: ausearch is missing"
    elif [ -n "$(refusals)" ]; then fail "SELinux refused something" "$(refusals)"
    else pass "SELinux refused the browser nothing in the last ten minutes"; fi
}

# ---------------------------------------------------------------- slow
# hold_portal SECONDS|off: the document portal needs this long to start
hold_portal() {
    local dir="/run/user/$ID/systemd/user.control/xdg-document-portal.service.d"
    [ "$1" != off ] || [ -e "$dir/nzh.conf" ] || return 0
    if [ "$1" = off ]; then rm -f "$dir/nzh.conf"; rmdir "$dir" 2>/dev/null
    else mkdir -p "$dir"; printf '[Service]\nExecStartPre=/usr/bin/sleep %s\nTimeoutStartSec=300\n' "$1" > "$dir/nzh.conf"; chown -R "$ID:$GID" "/run/user/$ID/systemd/user.control"; fi
    systemctl --user -M "$WHO@" daemon-reload
    systemctl --user -M "$WHO@" stop xdg-document-portal.service 2>/dev/null
}
part_slow() {
    head_ "slow: the desktop is still starting"
    local out began told="/run/user/$ID/nizho-firefox.told" had=''
    [ ! -e "$told" ] || { had=1; rm -f "$told"; }
    hold_portal 9; began=$SECONDS
    out=$(as_user firefox --portal-check); began=$((SECONDS-began))
    if [ "$began" -lt 8 ]; then skip "the portal could not be held back (it answered after $began s)" "$out"
    elif grep -q '^PASS' <<<"$out"; then pass "a portal that needs 9 seconds is waited for ($began s)"
    else fail "a portal that needs 9 seconds is given up" "$out"; fi
    hold_portal 200
    if window "a portal that does not answer" 'Some parts of the desktop didn’t answer, so Firefox opens without them.' about:blank; then
        close_dialog
        check "and Firefox opens after it" wait_for 20 scopes_are 1
        stop "$UNIT"
        start firefox about:blank
        wait_for 45 scopes_are 1; check "the window comes once in a sign-in" no_dialog
        stop "$UNIT"
    fi
    hold_portal off
    [ -n "$had" ] || rm -f "$told"
    out=$(as_user firefox --portal-check)
    if grep -q '^PASS' <<<"$out"; then pass "the portal works again"; else fail "the portal does not work any more" "$out"; fi
}

# ---------------------------------------------------------------- dns
prefs_file() { find "$HOMEDIR/.local/share/nizho/firefox-profile" -name prefs.js -printf '%T@ %p\n' 2>/dev/null | sort -rn | head -1 | cut -d' ' -f2-; }
# Is a name that Firefox needs looked up at this computer's resolver?
at_resolver() {
    local name="nzh-$RANDOM$RANDOM.example.org"
    watch_names
    start firefox --headless "http://$name/"; sleep 25; stop "$UNIT"; stop_names
    looked_up "$name"
}
dns_ready() {
    if grep -A3 '"DNSOverHTTPS"' /usr/lib64/firefox/distribution/policies.json /etc/firefox/policies/policies.json 2>/dev/null | grep -q '"Locked": *true'; then skip "dns: this image does not let a person choose Firefox's own DNS"; return 1; fi
    getent ahosts example.org >/dev/null || { skip "dns: the VM is offline"; return 1; }
}
part_dns_before() {
    head_ "dns-before: Firefox's own DNS is chosen"
    local prefs
    dns_ready || return
    as_user firefox --headless --screenshot /dev/null about:blank >/dev/null
    prefs=$(prefs_file); [ -n "$prefs" ] || { skip "dns: Firefox made no profile"; return; }
    if at_resolver; then pass "as shipped, Firefox asks this computer's resolver"; else skip "dns: the resolver shows no lookup of Firefox, so this part proves nothing"; return; fi
    install -d -m 700 "$KEEP"; cp -p "$prefs" "$KEEP/prefs.js"; printf '%s\n' "$prefs" > "$KEEP/where"
    # What the setting "Max Protection" with the provider Quad9 writes.
    sed -i '/"network\.trr\.\|"doh-rollout\./d' "$prefs"
    printf 'user_pref("network.trr.mode", 3);\nuser_pref("network.trr.uri", "https://dns.quad9.net/dns-query");\n' >> "$prefs"
    if at_resolver; then fail "the choice has no effect"; else pass "with the choice, this computer's resolver does not see the names"; fi
    if at_resolver; then fail "it is lost after a restart of Firefox"; else pass "it stays after a restart of Firefox"; fi
    info "now restart or update the VM, sign in as $WHO and run: dns-after"
}
part_dns_after() {
    head_ "dns-after: it is still chosen"
    local prefs
    [ -s "$KEEP/where" ] || { skip "dns-before was not run"; return; }
    dns_ready || return
    prefs=$(cat "$KEEP/where"); info "running: $(bootc status --booted --format json 2>/dev/null | grep -o 'sha256:[0-9a-f]*' | head -1)"
    check "the setting is still in the profile" grep -q '"network.trr.mode", 3' "$prefs"
    if at_resolver; then fail "Firefox asks this computer's resolver again"; else pass "Firefox still asks the provider that was chosen"; fi
    sed -i '/"network\.trr\.\|"doh-rollout\./d' "$prefs"
    if at_resolver; then pass "turned off, Firefox asks this computer's resolver again"; else fail "turned off, the resolver still sees nothing"; fi
    # What the profile had about its own DNS before dns-before (a provider or names typed in, with the setting off) comes back.
    grep '"network\.trr\.\|"doh-rollout\.' "$KEEP/prefs.js" >> "$prefs"
    rm -rf "$KEEP"
}

[ "$(id -u)" = 0 ] || { say "run as root inside the test VM"; exit 2; }
systemd-detect-virt --vm -q || { say "this is not a virtual machine; refusing to run"; exit 2; }
ID=$(id -u "$WHO" 2>/dev/null) && [ -n "$WHO" ] && [ "$ID" != 0 ] || { say "name the test account: -u USER"; exit 2; }
GID=$(id -g "$WHO"); HOMENAME=$(getent passwd "$WHO" | cut -d: -f6)
HOMEDIR=$(realpath -e "$HOMENAME") || exit 2
for tool in firefox systemd-run busctl gio flatpak resolvectl kdialog python3 losetup; do command -v "$tool" >/dev/null || { say "missing: $tool"; exit 2; }; done
# shellcheck disable=SC2016
as_user sh -c 'test -n "$WAYLAND_DISPLAY"' || { say "$WHO is not signed in at the VM's screen"; exit 2; }
if [ "$(scopes)" != 0 ] || dialog_up; then say "close Firefox and its windows first"; exit 2; fi
for part in "$@"; do
    case "$part" in scope|links|answers|pages|downloads|slow|dns-before|dns-after) ;; *) say "no such part: $part"; exit 2 ;; esac
done
TMP=$(mktemp -d /var/tmp/nzh-ff.XXXXXX); PORT=''; LIST=''
trap clean_up EXIT
trap 'exit 130' INT TERM
for part in "$@"; do "part_${part//-/_}"; done
