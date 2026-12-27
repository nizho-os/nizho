#!/usr/bin/env python3
"""make-dot.py OUTDIR light|dark [WxH ...]: the Dot style's wallpaper, one JPEG per screen shape.

The two Nizho ribbons drawn as a halftone of round dots on a grid, for a Plasma wallpaper package
(OUTDIR/WIDTHxHEIGHT.jpg, quality 95, no chroma subsampling). Each size is drawn directly at that size, never
resized from another, so the dots stay round. Everything scales with k = min(W, H) / 900. No randomness and no
timestamps: the same arguments give the same bytes. Needs only Pillow.
"""
import math
import os
import sys

from PIL import Image, ImageDraw

# Same eight screen shapes as make-ribbon.sh: 16:9, 16:10, 3:2, 4:3, 21:9, 32:9, 5:4, and 9:16.
SIZES = ["3840x2160", "2880x1800", "3000x2000", "2048x1536", "3440x1440", "5120x1440", "1280x1024", "1440x2560"]

# background, halftone colour and alpha, grid-dot colour and alpha
PALETTE = {
    "light": ((0xEE, 0xEE, 0xEC), (0x1A, 0x1A, 0x1A), 0.80, (0, 0, 0), 0.075),
    "dark": ((0x0A, 0x0A, 0x0A), (0xE8, 0xE8, 0xE6), 0.55, (255, 255, 255), 0.07),
}
SS = 3  # supersampling


def curve(x, k, w, h, kk):
    base = h - (0.62 if k == 0 else 0.50) * h
    return base + math.sin((x / w) * math.pi * 1.05 + (0.9 if k else 0.2)) * (150 if k else 120) * kk \
        + (x / w) * (-260 if k else -180) * kk


def dot(d, x, y, r, value):
    d.ellipse((x - r, y - r, x + r, y + r), fill=value)


def render(w, h, mode):
    bg, fg, fa, gc, ga = PALETTE[mode]
    kk = min(w, h) / 900
    step, off = 12 * kk, 6 * kk
    halftone = Image.new("L", (w * SS, h * SS), 0)
    grid = Image.new("L", (w * SS, h * SS), 0)
    hd, gd = ImageDraw.Draw(halftone), ImageDraw.Draw(grid)
    ny, nx = int(math.ceil((h - off) / step)), int(math.ceil((w - off) / step))
    for j in range(ny):
        y = off + j * step
        for i in range(nx):
            x = off + i * step
            dot(gd, x * SS, y * SS, 1.0 * kk * SS, 255)
            s = 0.0
            for k in (0, 1):
                d = abs(y - curve(x, k, w, h, kk))
                ww = (120 if k else 70) * kk
                if d < ww:
                    s = max(s, math.pow(1 - d / ww, 1.6) * (1 if k else 0.7))
            if s > 0.04:
                dot(hd, x * SS, y * SS, (0.6 + s * 4.2) * kk * SS, 255)
    halftone = halftone.resize((w, h), Image.BOX).point(lambda v: round(v * fa))
    grid = grid.resize((w, h), Image.BOX).point(lambda v: round(v * ga))
    img = Image.new("RGB", (w, h), bg)
    img.paste(Image.new("RGB", (w, h), gc), (0, 0), grid)
    img.paste(Image.new("RGB", (w, h), fg), (0, 0), halftone)
    return img


def main(argv):
    if len(argv) < 3 or argv[2] not in PALETTE:
        print(__doc__, file=sys.stderr)
        return 2
    out, mode, sizes = argv[1], argv[2], argv[3:] or SIZES
    os.makedirs(out, exist_ok=True)
    for s in sizes:
        w, h = (int(v) for v in s.lower().split("x"))
        render(w, h, mode).save(os.path.join(out, f"{w}x{h}.jpg"), "JPEG", quality=95, subsampling=0)
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
