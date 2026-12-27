#!/bin/sh
# Runs the QML tests in scripts/qml at display scales 1, 1.25, 1.5, 1.75 and 2. Each run must pass with no failures
# and no skips. Needs Qt 6's qmltestrunner (a bare `qmltestrunner` on PATH can be Qt 5's).
set -eu
cd "$(dirname "$0")/.."
runner=
for d in /usr/lib/qt6/bin /usr/lib64/qt6/bin; do
    [ -x "$d/qmltestrunner" ] && runner="$d/qmltestrunner" && break
done
[ -n "$runner" ] || { echo "no Qt 6 qmltestrunner found" >&2; exit 2; }
# The shared QML modules the components import (org.nizho.motion, .widgets, .ribbon and .dot),
# put on an import path the way the image installs them.
# scripts/qml/fakes holds stand-ins for Plasma's modules, so the menu's adapters run with known values.
# fakes-drives is apart: the desktop itself uses the real engine module, so hidden sessions must not get it.
imports=$(mktemp -d)
trap 'rm -rf "$imports"' EXIT
mkdir -p "$imports/org/nizho"
ln -s "$PWD/desktop/nizho-motion" "$imports/org/nizho/motion"
ln -s "$PWD/desktop/plasma-widgets-common" "$imports/org/nizho/widgets"
ln -s "$PWD/desktop/plasma-ribbon-common" "$imports/org/nizho/ribbon"
ln -s "$PWD/desktop/plasma-dot-common" "$imports/org/nizho/dot"
status=0
for scale in 1 1.25 1.5 1.75 2; do
    out=$(QT_SCALE_FACTOR=$scale QT_QPA_PLATFORM=offscreen "$runner" -input scripts/qml -import "$imports" -import "$PWD/scripts/qml/fakes" -import "$PWD/scripts/qml/fakes-drives" 2>&1) || status=1
    totals=$(printf '%s\n' "$out" | grep '^Totals:' | tail -1)
    printf 'scale %s: %s\n' "$scale" "$totals"
    printf '%s\n' "$totals" | grep -q ' 0 failed, 0 skipped' || status=1
    printf '%s\n' "$out" | grep '^FAIL' || true
done
# The Dot style's pixels, at the same scales.
for scale in 1 1.25 1.5 2; do
    out=$(QT_SCALE_FACTOR=$scale QT_QPA_PLATFORM=offscreen "$runner" -input scripts/qml-dot -import "$imports" -import "$PWD/scripts/qml/fakes" 2>&1) || status=1
    totals=$(printf '%s\n' "$out" | grep '^Totals:' | tail -1)
    printf 'dot, scale %s: %s\n' "$scale" "$totals"
    printf '%s\n' "$totals" | grep -q ' 0 failed, 0 skipped' || status=1
    printf '%s\n' "$out" | grep '^FAIL' || true
done
# Edit mode inside the desktop, with stand-ins for Plasma's own objects (apart, or the other tests would get them).
out=$(QT_QPA_PLATFORM=offscreen "$runner" -input scripts/qml-edit -import "$imports" -import "$PWD/scripts/qml/fakes" -import "$PWD/scripts/qml-edit/fakes" 2>&1) || status=1
totals=$(printf '%s\n' "$out" | grep '^Totals:' | tail -1)
printf 'edit mode: %s\n' "$totals"
printf '%s\n' "$totals" | grep -q ' 0 failed, 0 skipped' || status=1
printf '%s\n' "$out" | grep '^FAIL' || true
# The Ribbon Dock's shapes, sizes, overflow, springs and launcher mark (plain JavaScript, so one scale is enough).
for file in tst_ribbon tst_motion tst_launcher; do
    out=$(QT_QPA_PLATFORM=offscreen "$runner" -input desktop/nizho-ribbon-dock/tests/$file.qml 2>&1) || status=1
    totals=$(printf '%s\n' "$out" | grep '^Totals:' | tail -1)
    printf 'ribbon dock, %s: %s\n' "$file" "$totals"
    printf '%s\n' "$totals" | grep -q ' 0 failed, 0 skipped' || status=1
    printf '%s\n' "$out" | grep '^FAIL' || true
done
# The sign-in theme must load with no extra module on any import path.
out=$(env -u QML_IMPORT_PATH -u QML2_IMPORT_PATH QT_QPA_PLATFORM=offscreen "$runner" -input scripts/qml-isolated 2>&1) || status=1
totals=$(printf '%s\n' "$out" | grep '^Totals:' | tail -1)
printf 'isolated (no module path): %s\n' "$totals"
printf '%s\n' "$totals" | grep -q ' 0 failed, 0 skipped' || status=1
printf '%s\n' "$out" | grep '^FAIL' || true
exit $status
