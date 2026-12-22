#!/bin/bash
# make-dynamic.sh: how wallpapers/dynamic/nizho-ribbon.avif was made. Run by hand, not by the image build.
#
#   make-dynamic.sh MORNING.png DAY.png EVENING.png NIGHT.png [OUTDIR]
#
# The four pictures are one artwork lit for morning, day, evening and night (the originals are 1672x941).
# Each is enlarged 4x with Real-ESRGAN (realesrgan-ncnn-vulkan v0.2.5.0, model realesrgan-x4plus, which
# this script expects on PATH). align-frames.py then lines the four up on the Day picture, because each
# original is a few pixels off the others and the blends would show doubled edges, and writes them at
# 3840x2160 with the same slight zoom (about 6 %). relight-frames.py then makes two more moods from the
# lined-up pictures, Sunrise (from Morning) and Afternoon (from Day), relit toward researched sky colours.
# A little grain goes on all six against banding.
#
# The result is a "solar" dynamic wallpaper for plasma-wallpapers-dynamic: manifest.json places each
# picture on the sun's path (Night until dawn, Sunrise as the sun comes up, Morning, Day from mid-morning,
# Afternoon as the sun lowers, Evening near sunset, Night again after dusk) and the wallpaper blends between
# them as the sun moves. The file is
# an AVIF image sequence (one frame per picture, in the order they first appear in manifest.json) with
# the schedule in XMP, the layout kdynamicwallpaperbuilder 5.0.1 writes. It is encoded with avifenc at
# quality 92, because the builder always uses libavif's default quality, which leaves visible blocks in
# the night sky. The system itself uses Fedora's unchanged plugin to show it.
#
# Needs realesrgan-ncnn-vulkan, ImageMagick 7, avifenc (libavif 1.x) and a python3 with opencv-python
# and numpy (PYTHON, default python3).
set -euo pipefail

[ $# -ge 4 ] || { echo "usage: make-dynamic.sh MORNING DAY EVENING NIGHT [OUTDIR]" >&2; exit 2; }
HERE=$(cd "$(dirname "$0")" && pwd)
OUT=${5:-$HERE}
PYTHON=${PYTHON:-python3}
WORK=$(mktemp -d)
trap 'rm -rf "$WORK"' EXIT

i=0
for name in Morning Day Evening Night; do
    i=$((i + 1))
    realesrgan-ncnn-vulkan -i "${!i}" -o "$WORK/$name-x4.png" -n realesrgan-x4plus -s 4 >/dev/null
done

# frame0..3 come out in the order the pairs are given: Morning, Day, Evening, Night
"$PYTHON" -I "$HERE/align-frames.py" "$2" "$1" "$WORK/Morning-x4.png" "$2" "$WORK/Day-x4.png" \
    "$3" "$WORK/Evening-x4.png" "$4" "$WORK/Night-x4.png" "$WORK"
i=0
for name in Morning Day Evening Night; do
    cp "$WORK/frame$i.png" "$WORK/$name-clean.png"
    i=$((i + 1))
done
"$PYTHON" -I "$HERE/relight-frames.py" "$WORK/Morning-clean.png" "$WORK/Day-clean.png" "$WORK/Evening-clean.png" "$WORK"
mv "$WORK/Sunrise.png" "$WORK/Sunrise-clean.png"
mv "$WORK/Afternoon.png" "$WORK/Afternoon-clean.png"
for name in Sunrise Morning Day Afternoon Evening Night; do
    magick "$WORK/$name-clean.png" -depth 16 -attenuate 0.06 +noise Gaussian -depth 8 "$WORK/$name.png"
done

# The schedule as kdynamicwallpaperbuilder stores it: base64 JSON, times as a fraction of a day,
# frames numbered in the order their file first appears in manifest.json. Prints the frame order.
order=$(python3 -I - "$HERE/manifest.json" "$WORK/solar.xmp" <<'PY'
import base64, json, sys
meta = json.load(open(sys.argv[1]))["Meta"]
files, solar = [], []
for m in meta:
    if m["FileName"] not in files:
        files.append(m["FileName"])
    h, mi = map(int, m["Time"].split(":"))
    solar.append({"Azimuth": m["SolarAzimuth"], "CrossFade": m["CrossFade"], "Elevation": m["SolarElevation"],
                  "Index": files.index(m["FileName"]), "Time": (h * 60 + mi) / 1440})
data = base64.b64encode(json.dumps(solar, separators=(",", ":")).encode()).decode()
open(sys.argv[2], "w").write(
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
for name in $order; do frames+=("$WORK/$name.png"); done
[ ${#frames[@]} -eq 6 ] || { echo "make-dynamic: manifest.json should name 6 pictures, got: $order" >&2; exit 1; }
avifenc -q 92 --yuv 444 --range full --cicp 2/2/2 -s 6 --timescale 1 --duration 1 --xmp "$WORK/solar.xmp" \
    "${frames[@]}" "$WORK/nizho-ribbon.avif" >/dev/null
cp "$WORK/nizho-ribbon.avif" "$OUT/nizho-ribbon.avif"
echo "$OUT/nizho-ribbon.avif"
