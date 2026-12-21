#!/bin/sh
# Measures how late frames are, on THIS machine. Numbers from a virtual machine say nothing about smoothness:
# run it on real hardware (the G14, the Nokia, the Victus) and quote the machine, panel, refresh rate, scale
# and power profile with every number. See docs/MEASURING-MOTION.md.
#
#   measure-motion.sh kwin-on          turn on KWin's frame log for the next login (a systemd drop-in)
#   measure-motion.sh kwin-off         turn it off again (it writes a line per frame)
#   measure-motion.sh kwin [FILE.csv]  late frames per second from KWin's log (default: the newest one found)
#   measure-motion.sh app CMD [ARG..]  run an app with Qt's scene-graph timing log and report its late frames
#   measure-motion.sh info             machine, panel, refresh rate, scale, power profile
#
# "Late" means: a frame that reached the screen more than half a refresh interval after it was due (KWin log),
# or a frame that took longer than one refresh interval to render (Qt log). The hitch ratio is the sum of
# the lateness in milliseconds per second of animation (Apple's bands: under 5 good, 5-10 noticeable,
# 10 or more distracting). Read an animating stretch, not an idle session: idle frames are not logged.
set -eu

dropin_dir="${XDG_CONFIG_HOME:-$HOME/.config}/systemd/user/plasma-kwin_wayland.service.d"
dropin="$dropin_dir/nizho-motion-log.conf"

info() {
    echo "machine: $(cat /sys/class/dmi/id/product_name 2>/dev/null || echo unknown)"
    echo "cpu governor: $(cat /sys/devices/system/cpu/cpu0/cpufreq/scaling_governor 2>/dev/null || echo unknown)"
    echo "power profile: $(powerprofilesctl get 2>/dev/null || echo unknown)"
    if command -v kscreen-doctor >/dev/null 2>&1; then
        kscreen-doctor -o 2>/dev/null | sed 's/\x1b\[[0-9;]*m//g' | grep -E "Output:|Modes:|Scale:|Geometry:" || true
    else
        echo "kscreen-doctor not found: write the panel size, refresh rate and scale down by hand"
    fi
}

analyse_kwin() {
    python3 -I - "$1" <<'PY'
import csv, sys
rows = []
with open(sys.argv[1], newline="") as f:
    for line in list(csv.reader(f))[1:]:
        if len(line) >= 6:
            try: rows.append([int(x) for x in line[:6]])
            except ValueError: pass
rows = rows[1:]                      # the first frame after start-up is always long
if not rows:
    sys.exit("no frames in " + sys.argv[1])
ref = rows[0][5]                     # refresh duration in ns
late = [max(0, p - t) for t, p, *_ in rows]
n = len(late)
animating_s = n * ref / 1e9          # frames are only logged while something changed on screen
over = sum(1 for l in late if l > ref / 2)
print("file: %s" % sys.argv[1])
print("refresh interval: %.2f ms (%.1f Hz)" % (ref / 1e6, 1e9 / ref))
print("frames logged: %d  (about %.1f s of animation)" % (n, animating_s))
print("late frames (over half a refresh): %d  = %.2f per second of animation" % (over, over / animating_s))
print("hitch ratio: %.1f ms per second  (under 5 good, 5-10 noticeable, 10+ distracting)" % (sum(late) / 1e6 / animating_s))
print("worst frame: %.1f ms late" % (max(late) / 1e6))
PY
}

case "${1:-}" in
    info) info ;;
    kwin-on)
        mkdir -p "$dropin_dir"
        printf '[Service]\nEnvironment=KWIN_LOG_PERFORMANCE_DATA=1\n' > "$dropin"
        systemctl --user daemon-reload
        echo "KWin's frame log is on from the next login. The file 'kwin perf statistics <output>.csv' is written in KWin's"
        echo "working directory (usually your home folder). Turn it off afterwards: $0 kwin-off" ;;
    kwin-off)
        rm -f "$dropin"; systemctl --user daemon-reload
        echo "KWin's frame log is off from the next login." ;;
    kwin)
        f="${2:-}"
        if [ -z "$f" ]; then
            f=$(find "$HOME" . -maxdepth 1 -name 'kwin perf statistics*.csv' -printf '%T@ %p\n' 2>/dev/null | sort -rn | head -1 | cut -d' ' -f2-)
        fi
        if [ -z "$f" ] || [ ! -f "$f" ]; then echo "no KWin log found: run '$0 kwin-on', log in again, do the gesture, then run this" >&2; exit 1; fi
        info; echo; analyse_kwin "$f" ;;
    app)
        shift; [ $# -gt 0 ] || { echo "usage: $0 app CMD [ARG..]" >&2; exit 2; }
        log=$(mktemp); trap 'rm -f "$log"' EXIT
        # The loop logs one line per frame; the loop kind (basic or threaded) is in the line.
        QT_LOGGING_RULES="qt.scenegraph.time.renderloop.debug=true" QSG_INFO=1 "$@" 2>"$log" || true
        info; echo
        python3 -I - "$log" <<'PY'
import re, sys
frames = []
loop = set()
for line in open(sys.argv[1], errors="replace"):
    m = re.search(r"Frame rendered with '(\w+)' render loop in (\d+) ms", line)
    if m:
        loop.add(m.group(1)); frames.append(int(m.group(2)))
if not frames:
    sys.exit("no frame lines in the Qt log (the app may use the software renderer's other loop, or did not animate)")
print("render loop: %s" % ", ".join(sorted(loop)))
print("frames logged: %d, median render time %d ms, worst %d ms" % (len(frames), sorted(frames)[len(frames)//2], max(frames)))
print("Compare each with the refresh interval above: 8.3 ms at 120 Hz, 16.7 ms at 60 Hz.")
print("Frames over 16 ms: %d; over 8 ms: %d" % (sum(f > 16 for f in frames), sum(f > 8 for f in frames)))
PY
        ;;
    *) sed -n '2,19p' "$0" | sed 's/^# \{0,1\}//'; exit 2 ;;
esac
