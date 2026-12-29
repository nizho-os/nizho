# Installed into /etc by nizho-leave, not by the image. startplasma reads it before KWin and the desktop start, in
# Nizho and in the system the computer moved to. It prints nothing and sets no variable: startplasma reads the
# environment it leaves behind. Its messages go to the journal.
if [ ! -e /usr/lib/nizho-release ] || [ -e "$HOME/.local/share/nizho/leave/now" ] || [ -e "$HOME/.local/share/nizho/leave/moving" ]; then
    timeout 20 systemd-cat -t nizho-left /usr/bin/python3 -I /etc/nizho/leave/nizho-left desktop </dev/null >/dev/null 2>&1 || :
fi
