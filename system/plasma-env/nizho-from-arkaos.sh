# Sourced by startplasma before KWin and plasmashell start. On a computer switched from ArkaOS it saves the
# ArkaOS desktop files at the first Nizho login, before plasmashell rewrites them (nizho-from-arkaos
# --session-save); the autostart entry applies the Nizho look later. startplasma reads the environment this
# script leaves behind, so it prints nothing and sets no variable. Its messages go to the journal.
if [ -e /var/lib/arkaos-firstboot-done ]; then
    timeout 20 systemd-cat -t nizho-from-arkaos /usr/libexec/nizho-from-arkaos --session-save </dev/null >/dev/null 2>&1 || :
fi
