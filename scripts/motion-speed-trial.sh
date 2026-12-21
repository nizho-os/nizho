#!/bin/sh
# A blind trial of KWin's animation speed on real hardware: 1.0 (today's default) against 0.75. It only changes
# the user's own setting (AnimationDurationFactor in ~/.config/kdeglobals); it never changes what Nizho ships.
#
#   motion-speed-trial.sh pick     choose 1.0 or 0.75 at random for today, apply it, and do NOT say which
#   motion-speed-trial.sh reveal   say which one the last pick was, so it can be written next to the day's notes
#   motion-speed-trial.sh normal   set 1.0
#   motion-speed-trial.sh quick    set 0.75
#   motion-speed-trial.sh status   print the current value
#
# Use one day each (run `pick` in the morning on two days; the second day gets the other value), write down how it
# felt each evening before looking, then `reveal`. Windows already open pick the new speed up at once; log out
# and in again if something looks unchanged. Back to the default afterwards: `normal`.
set -eu
state="${XDG_STATE_HOME:-$HOME/.local/state}/nizho-motion-trial"

apply() {
    kwriteconfig6 --file kdeglobals --group KDE --key AnimationDurationFactor "$1"
    for q in qdbus6 qdbus; do
        if command -v "$q" >/dev/null 2>&1; then "$q" org.kde.KWin /KWin reconfigure >/dev/null 2>&1 && break; fi
    done
}

case "${1:-}" in
    normal) apply 1; echo "animation speed: 1.0" ;;
    quick) apply 0.75; echo "animation speed: 0.75" ;;
    status) kreadconfig6 --file kdeglobals --group KDE --key AnimationDurationFactor --default 1 ;;
    pick)
        mkdir -p "$state"
        last=$(cat "$state/last" 2>/dev/null || true)
        # The second day gets the value the first day did not.
        if [ "$last" = 1 ]; then v=0.75
        elif [ "$last" = 0.75 ]; then v=1
        elif [ "$(od -An -N1 -tu1 /dev/urandom | tr -d ' ')" -lt 128 ]; then v=1
        else v=0.75; fi
        echo "$v" > "$state/last"; apply "$v"
        echo "Today's animation speed is set. Not saying which: use the computer, note how it felt, then run: $0 reveal" ;;
    reveal) echo "the last pick was: $(cat "$state/last" 2>/dev/null || echo none)" ;;
    *) sed -n '2,15p' "$0" | sed 's/^# \{0,1\}//'; exit 2 ;;
esac
