# shellcheck shell=sh
# Sourced by Plasma into the session shell before KWin starts (not executed). Sorts before
# nizho-virtual-keyboard.sh, which reads the KWin setting this may change.
#
# fcitx5 wrote its old profile back when the last session ended, so a typing choice made in that
# session is written again here, once. See nizho-typing.
if [ -f "${XDG_CONFIG_HOME:-$HOME/.config}/nizho/typing-next" ]; then
    /usr/bin/nizho-typing again >/dev/null 2>&1 || :
fi
