#!/bin/sh
# make-ribbon.sh SRC OUTDIR [FX FY [PNG4K]]: one picture per common screen shape, for a Plasma wallpaper package
# (contents/images/WIDTHxHEIGHT.jpg, quality 95, no chroma subsampling). If PNG4K is given, the 3840x2160 crop is also
# written there as a PNG. Plasma shows the one closest to each screen, still placed with
# "Scaled and Cropped", so nothing is stretched. Each is scaled to cover its size and cropped around the focal
# point FX, FY (fractions of the source; default the ribbon's bright crest), so that stays in view on 4:3 and
# ultrawide screens alike. Fine grain is added while going from 16 to 8 bits so enlarged gradients don't band.
set -eu
SRC=$1 OUT=$2 FX=${3:-0.60} FY=${4:-0.42} PNG4K=${5:-}
mkdir -p "$OUT"
# One thread and a fixed seed: the same grain, so the same file, on every image build.
export MAGICK_THREAD_LIMIT=1
SIZE=$(magick identify -format '%w %h' "$SRC")
SW=${SIZE% *} SH=${SIZE#* }
one() {
    W=${1%x*} H=${1#*x}
    eval "$(awk -v sw="$SW" -v sh="$SH" -v w="$W" -v h="$H" -v fx="$FX" -v fy="$FY" 'BEGIN{
        k = (w / sw > h / sh) ? w / sw : h / sh; rw = int(sw * k + 0.999); rh = int(sh * k + 0.999);
        x = int(fx * rw - w / 2); y = int(fy * rh - h / 2);
        if (x < 0) x = 0; if (y < 0) y = 0; if (x > rw - w) x = rw - w; if (y > rh - h) y = rh - h;
        printf "RW=%d RH=%d X=%d Y=%d\n", rw, rh, x, y }')"
    if [ -n "$PNG4K" ] && [ "$W" = 3840 ]; then
        magick "$SRC" -depth 16 -filter Lanczos -resize "${RW}x${RH}!" -crop "${W}x${H}+${X}+${Y}" +repage \
            -seed 1 -attenuate 0.25 +noise Uniform -depth 8 -quality 95 -sampling-factor 4:4:4 -write "$OUT/${W}x${H}.jpg" \
            -define png:compression-level=6 -define png:exclude-chunks=date,time "$PNG4K"
    else
        magick "$SRC" -depth 16 -filter Lanczos -resize "${RW}x${RH}!" -crop "${W}x${H}+${X}+${Y}" +repage \
            -seed 1 -attenuate 0.25 +noise Uniform -depth 8 -quality 95 -sampling-factor 4:4:4 "$OUT/${W}x${H}.jpg"
    fi
}
# 16:9, 16:10, 3:2, 4:3, 21:9, 32:9, 5:4, and 9:16 for a screen turned on its side
for s in 3840x2160 2880x1800 3000x2000 2048x1536 3440x1440 5120x1440 1280x1024 1440x2560; do
    one "$s" &
done
wait
[ -z "$PNG4K" ] || [ -s "$PNG4K" ] || { echo "make-ribbon: $PNG4K missing" >&2; exit 1; }
for s in 3840x2160 2880x1800 3000x2000 2048x1536 3440x1440 5120x1440 1280x1024 1440x2560; do
    [ -s "$OUT/$s.jpg" ] || { echo "make-ribbon: $s missing" >&2; exit 1; }
done
