# shellcheck shell=sh
# Sourced by Plasma into the session shell before KWin starts (not executed). A version of Nizho without the moving
# wallpaper (docs/LEFT-OUT-PARTS.md) shows the still one, and a later version that has it moves again.
timeout 5 /usr/libexec/nizho-wallpaper-still </dev/null >/dev/null 2>&1 || :
