#!/bin/bash
# make-pictures.sh: the ready-made pictures of nizho-first-picture, from the wallpaper itself.
#
#     make-pictures.sh nizho-ribbon.avif dynamic; make-pictures.sh emerald-waves.avif emerald-waves
#
# For each light in the wallpaper file (night, sunrise, morning, day, afternoon, evening) N.jpg is the plain picture
# and N-rest.jpg the Ribbon as it rests before it opens (../wallpapers/reveal at time 0). "schedule" is the
# wallpaper's day (manifest.json; Emerald Waves has one picture for all of it), and "made-from" the sums of everything they were made from: a check fails when
# the wallpaper or the opening changes and this was not run again. Needs avifdec, ImageMagick, Qt's qml and Xvfb
# (which keeps it away from the screen).
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd); walls=$here/../wallpapers
avif=$(realpath "$walls/dynamic/$1"); out=$(realpath -m "$here/pictures/$2"); W=1920 H=1080
work=$(mktemp -d); trap 'rm -r "$work"; [ -z "${XP:-}" ] || kill "$XP"' EXIT
mkdir -p "$out" "$work/run"; chmod 700 "$work/run"
avifdec --index all "$avif" "$work/p.png" >/dev/null
[ -e "$work/p-0000000000.png" ] || mv "$work"/p*.png "$work/p-0000000000.png"
args=(); n=0
for f in "$work"/p-*.png; do args+=("$f" "$work/$n-rest.png"); n=$((n + 1)); done
exec 6<> <(:); Xvfb -displayfd 6 -screen 0 ${W}x${H}x24 -nolisten tcp >/dev/null 2>&1 & XP=$!
read -r -t 10 display <&6
env -i PATH=/usr/bin:/usr/lib64/qt6/bin:/usr/lib/qt6/bin LANG=C.UTF-8 HOME="$work" XDG_RUNTIME_DIR="$work/run" DISPLAY=":$display" LIBGL_ALWAYS_SOFTWARE=1 \
    QT_QPA_PLATFORM=xcb QSG_RHI_BACKEND=opengl QT_FORCE_STDERR_LOGGING=1 timeout 120 "$(command -v qml6 || echo qml)" "$here/Rest.qml" -- "$walls/reveal" "${2%%-*}" $W $H "${args[@]}"
i=0
for f in "$work"/p-*.png; do
    for kind in "" -rest; do
        src=$f; [ -z "$kind" ] || src=$work/$i-rest.png
        magick "$src" -resize ${W}x${H} -strip -sampling-factor 4:4:4 -quality 88 "$out/$i$kind.jpg"
    done
    i=$((i + 1))
done
python3 -I - "$walls/dynamic/manifest.json" $i > "$out/schedule" <<'PY'
import json, sys
if sys.argv[2] == "1":
    print("0 90 0 0.25 0")
    sys.exit()
files = []
for m in json.load(open(sys.argv[1]))["Meta"]:
    if m["FileName"] not in files:
        files.append(m["FileName"])
    h, mi = map(int, m["Time"].split(":"))
    print(m["SolarElevation"], m["SolarAzimuth"], int(m["CrossFade"]), (h * 60 + mi) / 1440, files.index(m["FileName"]))
PY
cd "$walls" && sha256sum "dynamic/$1" reveal/reveal.frag.qsb reveal/edges.png reveal/NizhoReveal.qml dynamic/manifest.json > "$out/made-from"
