#!/bin/bash
# make-qml-cache.sh QMLCACHEGEN DIR...: put the compiled form of every QML and JavaScript file beside it (x.qml, x.qmlc).
#
# Qt compiles QML the first time and keeps the result in the user's cache, but only if the file has a time. In an
# image system every file under /usr has time 0, so Qt never kept anything and compiled the whole desktop again at
# every sign-in. It does use a compiled file it finds beside the source, whatever the time. Such a file fits one
# version of Qt only (Qt checks, and compiles the source if it does not fit), so this runs in the image, last.
#
# Modules that carry their compiled code inside the library say so in qmldir (prefer :/...) and are left out. A
# file that does not compile here is named and left as it is: Qt reports it, or never loads it, as before.
set -u
gen=$1; shift
[ -x "$gen" ] || { echo "make-qml-cache: no qmlcachegen at $gen" >&2; exit 1; }
one() {
    gen=$1 f=$2
    [ -f "${f%/*}/qmldir" ] && grep -q '^prefer :/' "${f%/*}/qmldir" && exit 0
    if "$gen" --only-bytecode -o "${f}c" "$f" >/dev/null 2>&1; then echo made
    else rm -f "${f}c"; echo "make-qml-cache: not compiled: $f"; fi
    rm -f "${f}c.aotstats"
}
export -f one
# shellcheck disable=SC2016  # bash -c expands them
out=$(find "$@" -type f \( -name '*.qml' -o -path '*/ui/*.js' -o -path '*/code/*.js' -o -path '*/qml/*.js' \) -print0 | xargs -0 -r -n 1 -P "$(nproc)" bash -c 'one "$0" "$1"' "$gen")
printf '%s\n' "$out" | grep -v '^made$'
n=$(printf '%s\n' "$out" | grep -c '^made$')
echo "make-qml-cache: $n files compiled"
[ "$n" -gt 0 ]
