#!/bin/sh
# Build nizho-first-picture: build.sh OUTPUT. Needs gcc, wayland-devel, wayland-protocols-devel, libjpeg-turbo-devel and libpng-devel.
set -eu
here=$(cd "$(dirname "$0")" && pwd); out=$1; work=$(mktemp -d); trap 'rm -r "$work"' EXIT
p=/usr/share/wayland-protocols/stable
for x in "viewporter $p/viewporter/viewporter.xml" "xdg-shell $p/xdg-shell/xdg-shell.xml" "wlr-layer-shell $here/wlr-layer-shell-unstable-v1.xml"; do
    wayland-scanner client-header "${x#* }" "$work/${x%% *}-client.h"
    wayland-scanner private-code "${x#* }" "$work/${x%% *}.c"
done
gcc -O2 -Wall -Wextra -I"$work" -o "$out" "$here/nizho-first-picture.c" "$work"/*.c -lwayland-client -ljpeg -lpng -lm
