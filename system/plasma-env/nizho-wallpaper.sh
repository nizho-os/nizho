# shellcheck shell=sh
# Sourced by Plasma into the session shell before KWin starts (not executed). Puts the place the
# day's wallpaper follows into the saved settings before the desktop reads them, so the first
# picture is already the right one after a time zone change and at a new account's first sign-in.
timeout 5 /usr/libexec/nizho-wallpaper prepare </dev/null >/dev/null 2>&1 || :
