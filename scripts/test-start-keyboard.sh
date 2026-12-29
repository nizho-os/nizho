#!/bin/sh
# test-start-keyboard.sh LIST: does the first part of the start (the initramfs) read the disk PIN with the keyboard that
# stands on the kernel command line? LIST is what `lsinitrd` prints. Run by the image build, which stops if not.
#   - systemd-vconsole-setup loads the keymap named by rd.vconsole.keymap, with loadkeys, from kbd's own files.
#   - plymouth reads the keys from that console only while /etc/vconsole.conf names no XKB layout there. With one it would
#     use that layout and ignore the command line (plymouth 24.004.60, ply-device-manager.c, parse_vconsole_conf).
set -eu
[ $# -eq 1 ] || { echo "usage: test-start-keyboard.sh LIST (what lsinitrd prints)" >&2; exit 2; }
for file in usr/bin/loadkeys usr/bin/gzip usr/lib/systemd/systemd-vconsole-setup \
    usr/lib/kbd/keymaps/xkb/fr.map.gz usr/lib/kbd/keymaps/xkb/de.map.gz usr/lib/kbd/keymaps/xkb/us.map.gz; do
  grep -Eq "(^| )$file( |\$)" "$1" || { echo "the start can't load a keyboard: $file is missing" >&2; exit 1; }
done
if grep -Eq '(^| )etc/vconsole\.conf( |$)' "$1"; then
  echo "etc/vconsole.conf is in the start files: plymouth may ignore the keyboard chosen in the installer" >&2; exit 1
fi
