#!/bin/bash
# make-dynamic.sh: how nizho-ribbon.avif and emerald-waves.avif here were made. Run by hand, not by the image build.
#
#   make-dynamic.sh EMERALD.png MORNING.png DAY.png EVENING.png [OUTDIR]
#
# One ribbon in every light. Emerald is "Emerald Waves Over Graphite Curves" (../ribbon-dark.png), the wallpaper of the
# dark look at every hour, and all the others follow its lines. Morning, Day and Evening are the same artwork in three
# other lights (the originals are 1672x941). Each is enlarged 4x with Real-ESRGAN (realesrgan-ncnn-vulkan v0.2.5.0,
# model realesrgan-x4plus, which this script expects on PATH). fit-frames.py cuts 1.5 % off Emerald and moves the other
# three onto its lines, because each original is a few pixels off and the blends would show doubled edges; it writes
# them at 3840x2160. relight-frames.py makes the rest: Sunrise and Morning from Morning, Afternoon from Day, and Night,
# dark blue, from Emerald. A little grain goes on all seven against banding. After a change of Emerald or of the cut,
# run ../reveal/make-edges.py on the new Emerald picture, and ../../first-picture/make-pictures.sh after any change.
#
# The result is a "solar" dynamic wallpaper for plasma-wallpapers-dynamic: manifest.json places each
# picture on the sun's path (Night until dawn, Sunrise as the sun comes up, Morning, Day from mid-morning,
# Afternoon as the sun lowers, Evening near sunset, Night again after dusk) and the wallpaper blends between
# them as the sun moves. The file is
# an AVIF image sequence (one frame per picture, in the order they first appear in manifest.json) with
# the schedule in XMP, the layout kdynamicwallpaperbuilder 5.0.1 writes. It is encoded with avifenc at
# quality 89 (Emerald Waves: 90) with every frame on its own (-k 1), because the builder always uses libavif's default quality, and
# frames that build on each other leave visible blocks in the dark blue sky. emerald-waves.avif is the same with
# one picture for the whole day. To show Emerald Waves in the dark look only at night, put a file with daytime
# pictures and Emerald's night in its place (this repository had one: edf14a384); nothing else changes. The system itself uses Fedora's unchanged plugin to show it.
#
# Needs realesrgan-ncnn-vulkan, ImageMagick 7, avifenc (libavif 1.x) and a python3 with opencv-python,
# numpy and Pillow (PYTHON, default python3).
set -euo pipefail

[ $# -ge 4 ] || { echo "usage: make-dynamic.sh EMERALD MORNING DAY EVENING [OUTDIR]" >&2; exit 2; }
HERE=$(cd "$(dirname "$0")" && pwd)
OUT=${5:-$HERE}
PYTHON=${PYTHON:-python3}
WORK=$(mktemp -d)
trap 'rm -rf "$WORK"' EXIT

i=0
for name in Emerald Morning Day Evening; do
    i=$((i + 1))
    realesrgan-ncnn-vulkan -i "${!i}" -o "$WORK/$name-x4.png" -n realesrgan-x4plus -s 4 >/dev/null
done

"$PYTHON" -I "$HERE/fit-frames.py" "$1" "$2" "$3" "$4" "$WORK"
"$PYTHON" -I "$HERE/relight-frames.py" "$WORK"
for name in Emerald Day Evening; do mv "$WORK/$name-fitted.png" "$WORK/$name.png"; done
for name in Sunrise Morning Day Afternoon Evening Night Emerald; do
    magick "$WORK/$name.png" -depth 16 -attenuate 0.06 +noise Gaussian -depth 8 "$WORK/$name-ready.png"
done

# The schedule as kdynamicwallpaperbuilder stores it: base64 JSON, times as a fraction of a day,
# frames numbered in the order their file first appears in manifest.json. Prints the frame order. one.xmp is
# for a file with a single picture.
order=$(python3 -I - "$HERE/manifest.json" "$WORK/solar.xmp" "$WORK/one.xmp" <<'PY'
import base64, json, sys
meta = json.load(open(sys.argv[1]))["Meta"]
files, solar = [], []
for m in meta:
    if m["FileName"] not in files:
        files.append(m["FileName"])
    h, mi = map(int, m["Time"].split(":"))
    solar.append({"Azimuth": m["SolarAzimuth"], "CrossFade": m["CrossFade"], "Elevation": m["SolarElevation"],
                  "Index": files.index(m["FileName"]), "Time": (h * 60 + mi) / 1440})
one = [{"Azimuth": 90, "CrossFade": False, "Elevation": 0, "Index": 0, "Time": 0.25}]
for path, times in ((sys.argv[2], solar), (sys.argv[3], one)):
    data = base64.b64encode(json.dumps(times, separators=(",", ":")).encode()).decode()
    open(path, "w").write(
        '<?xpacket begin="" id="W5M0MpCehiHzreSzNTczkc9d"?>\n<!--\n'
        '    SPDX-FileCopyrightText: 2020 Vlad Zahorodnii <vlad.zahorodnii@kde.org>\n\n'
        '    SPDX-License-Identifier: CC0-1.0\n-->\n'
        '<x:xmpmeta xmlns:x="adobe:ns:meta/">\n'
        '  <rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">\n'
        '    <rdf:Description xmlns:plasma="http://ns.kde.org/xmp/1.0/plasma/" rdf:about=""'
        f' plasma:dynamic-wallpaper-solar="{data}"/>\n'
        '  </rdf:RDF>\n</x:xmpmeta>\n<?xpacket end="w"?>\n')
print(" ".join(f.removeprefix("Nizho-Ribbon-").removesuffix(".jpg") for f in files))
PY
)
frames=()
for name in $order; do frames+=("$WORK/$name-ready.png"); done
[ ${#frames[@]} -eq 6 ] || { echo "make-dynamic: manifest.json should name 6 pictures, got: $order" >&2; exit 1; }
# 89 for the six: 90 keeps nearly all of the grain and makes the file almost twice as large, 88 loses it and shows steps.
encode=(avifenc -k 1 --yuv 444 --range full --cicp 2/2/2 -s 6 --timescale 1 --duration 1)
"${encode[@]}" -q 89 --xmp "$WORK/solar.xmp" "${frames[@]}" "$WORK/nizho-ribbon.avif" >/dev/null
"${encode[@]}" -q 90 --xmp "$WORK/one.xmp" "$WORK/Emerald-ready.png" "$WORK/emerald-waves.avif" >/dev/null
cp "$WORK/nizho-ribbon.avif" "$WORK/emerald-waves.avif" "$OUT/"
echo "$OUT/nizho-ribbon.avif $OUT/emerald-waves.avif"
