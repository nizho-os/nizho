#!/bin/sh
# Builds the screen saver's shaders into the .qsb files that are committed beside them.
# Run after any change to a .frag file. Needs qsb from Qt 6 (qt6-shadertools).
set -eu
cd "$(dirname "$0")"
qsb=
for d in /usr/lib/qt6/bin /usr/lib64/qt6/bin; do
    [ -x "$d/qsb" ] && qsb="$d/qsb" && break
done
[ -n "$qsb" ] || { echo "no qsb found" >&2; exit 2; }
for s in field faces final; do
    "$qsb" --qt6 -o "$s.frag.qsb" "$s.frag"
done
# checks.yml compares: a shader changed without running this fails there.
sha256sum field.frag faces.frag final.frag field.frag.qsb faces.frag.qsb final.frag.qsb > shaders.sha256
