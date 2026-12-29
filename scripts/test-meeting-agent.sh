#!/bin/sh
# Integration check for nizho-meeting on a PRIVATE session bus with fake servers and
# fake balooctl6/systemctl on PATH. It never touches the real session, the real
# systemctl or any real notification server.
# Usage: scripts/test-meeting-agent.sh [target-dir]   (needs a debug build of the examples)
set -eu
B="${1:-${CARGO_TARGET_DIR:-nizho-shell/target}}"
T="$B/debug"
[ -x "$T/nizho-meeting" ] && [ -x "$T/examples/fake_server" ] || {
  # In CI this is a failure: a test nobody runs proves nothing.
  [ -z "${CI:-}" ] || { echo "FAIL: nizho-meeting is not built in $T" >&2; exit 2; }
  echo "SKIP: needs a build first: cargo build -p nizho-meeting --bins --examples"; exit 0; }
if [ -z "${NIZHO_MEETING_INNER:-}" ]; then
  # Re-run inside a private bus. The daemon gets its own runtime folder: with the real one, a
  # portal it starts would take over the folder of the desktop's own portal and stop it.
  R=$(mktemp -d)
  exec env NIZHO_MEETING_INNER="$R" XDG_RUNTIME_DIR="$R" dbus-run-session -- "$0" "$B"
fi

W=$(mktemp -d)
trap 'kill $(jobs -p) 2>/dev/null || true; rm -rf "$W" "$NIZHO_MEETING_INNER"' EXIT
mkdir -p "$W/bin" "$W/run"
unset INVOCATION_ID
export XDG_RUNTIME_DIR="$W/run"
export PATH="$W/bin:$PATH"
LOG="$W/log"
for n in balooctl6 systemctl; do
  printf '#!/bin/sh\necho "%s $*" >> %s\n' "$n" "$LOG" > "$W/bin/$n"
  chmod +x "$W/bin/$n"
done
cat >> "$W/bin/balooctl6" <<'X'
[ "$1" = status ] && echo "Baloo File Indexer is running"
exit 0
X
cat >> "$W/bin/systemctl" <<'X'
[ "$2" = is-active ] && { case "$4" in graphical-session.target|app-org.kde.discover.notifier@autostart.service) exit 0;; esac; exit 3; }
exit 0
X
: > "$LOG"
fail() { echo "FAIL: $*" >&2; echo "--- agent"; cat "$W/agent" 2>/dev/null; echo "--- fakes"; cat "$W"/f-* 2>/dev/null; echo "--- log"; cat "$LOG"; exit 1; }
prop() { busctl --user get-property org.nizho.Meeting1 /org/nizho/Meeting1 org.nizho.Meeting1 "$1" | cut -d' ' -f2; }
waitfor() { i=0; while ! eval "$1"; do i=$((i+1)); [ $i -gt 100 ] && fail "timeout: $1"; sleep 0.1; done; }
fake() { env "${2:-NIZHO_UNUSED=1}" "$T/examples/fake_server" "$1" > "$W/f-$1" 2>&1 & echo $! ; }

echo "1. all servers, reminder with action, restore"
N=$(fake notif FAKE_ACTION=1); fake screen >/dev/null; fake power >/dev/null
waitfor "grep -q 'notif READY' $W/f-notif && grep -q 'screen READY' $W/f-screen && grep -q 'power READY' $W/f-power"
NIZHO_MEETING_REMIND_SECS=1 "$T/nizho-meeting" run > "$W/agent" 2>&1 &
A=$!
waitfor "busctl --user list | grep -q org.nizho.Meeting1"
[ "$(prop DoNotDisturb)" = true ] && [ "$(prop ScreenHold)" = true ] && [ "$(prop PowerHold)" = true ] || fail "props"
grep -q "balooctl6 suspend" "$LOG" || fail "baloo not suspended"
grep -q "systemctl --user stop app-org.kde.discover.notifier@autostart.service" "$LOG" || fail "notifier not stopped"
waitfor "grep -q 'notif NOTIFY' $W/f-notif"
grep 'notif NOTIFY' "$W/f-notif" | grep -q 'urgency=.*2' || fail "urgency"
grep 'notif NOTIFY' "$W/f-notif" | grep -q 'turn-off' || fail "action"
grep 'notif NOTIFY' "$W/f-notif" | grep -q 'desktop-entry' || fail "desktop entry"
waitfor "! kill -0 $A 2>/dev/null"      # the action ends the agent outside systemd
grep -q "balooctl6 resume" "$LOG" || fail "baloo not resumed"
grep -q "systemctl --user start app-org.kde.discover.notifier@autostart.service" "$LOG" || fail "notifier not started"
grep -q "notif UNINHIBIT" "$W/f-notif" || fail "uninhibit"
[ -z "$(ls "$W/run/nizho")" ] || fail "markers left"
kill "$N"; pkill -f "fake_server" 2>/dev/null || true; sleep 0.3

echo "2. server killed with -9 and back: re-inhibit, props follow"
: > "$LOG"
N=$(fake notif); fake screen >/dev/null; fake power >/dev/null
waitfor "grep -q 'power READY' $W/f-power"
"$T/nizho-meeting" run > "$W/agent" 2>&1 &
A=$!
waitfor "busctl --user list | grep -q org.nizho.Meeting1"
kill -9 "$N"
waitfor "[ \"\$(prop DoNotDisturb)\" = false ]"
N=$(fake notif)
waitfor "[ \"\$(prop DoNotDisturb)\" = true ]"
kill -TERM "$A"; waitfor "! kill -0 $A 2>/dev/null"

echo "3. notification server without Inhibit: stays up, hold is false"
pkill -f "fake_server" 2>/dev/null || true; sleep 0.3
fake notif-bare >/dev/null; fake screen >/dev/null
waitfor "grep -q 'screen READY' $W/f-screen"
"$T/nizho-meeting" run > "$W/agent" 2>&1 &
A=$!
waitfor "busctl --user list | grep -q org.nizho.Meeting1"
[ "$(prop DoNotDisturb)" = false ] && [ "$(prop ScreenHold)" = true ] && [ "$(prop PowerHold)" = false ] || fail "bare props"
kill -TERM "$A"; waitfor "! kill -0 $A 2>/dev/null"
echo "OK"
