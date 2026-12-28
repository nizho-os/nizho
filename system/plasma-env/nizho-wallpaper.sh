# shellcheck shell=sh
# Sourced by Plasma into the session shell before KWin starts (not executed). Puts the place the
# day's wallpaper follows into the saved settings before the desktop reads them, so the first
# picture is already the right one after a time zone change and at a new account's first sign-in.
# What the last session's desktop and bar said about themselves (nizho-first-picture, nizho-dock-switch) is over.
rm -f "${XDG_RUNTIME_DIR:-/nowhere}/nizho-desktop-shown.ini" "${XDG_RUNTIME_DIR:-/nowhere}/nizho-bar-shown.ini"
# First: a version of Nizho without the moving wallpaper shows the still one.
timeout 5 /usr/libexec/nizho-wallpaper-still </dev/null >/dev/null 2>&1 || :
timeout 5 /usr/libexec/nizho-wallpaper prepare </dev/null >/dev/null 2>&1 || :
