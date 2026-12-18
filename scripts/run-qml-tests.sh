#!/bin/sh
# Runs the Dot QML tests at every display scale. Each run must pass with no failures and no skips.
# Needs Qt 6's qmltestrunner (a bare `qmltestrunner` on PATH can be Qt 5's).
set -eu
cd "$(dirname "$0")/.."
runner=
for d in /usr/lib/qt6/bin /usr/lib64/qt6/bin; do
    [ -x "$d/qmltestrunner" ] && runner="$d/qmltestrunner" && break
done
[ -n "$runner" ] || { echo "no Qt 6 qmltestrunner found" >&2; exit 2; }
status=0
for scale in 1 1.25 1.5 2; do
    out=$(QT_SCALE_FACTOR=$scale QT_QPA_PLATFORM=offscreen "$runner" -input scripts/qml-tests 2>&1) || status=1
    totals=$(printf '%s\n' "$out" | grep '^Totals:' | tail -1)
    printf 'scale %s: %s\n' "$scale" "$totals"
    printf '%s\n' "$totals" | grep -q ' 0 failed, 0 skipped' || status=1
    printf '%s\n' "$out" | grep '^FAIL' || true
done
exit $status
