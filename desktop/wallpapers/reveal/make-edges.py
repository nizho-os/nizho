#!/usr/bin/env python3
"""make-edges.py: the Ribbon's strand edges as a small table for reveal.frag.

    python3 make-edges.py DAY.png edges.png [CHECK.png]     # DAY.png: the Day picture of nizho-ribbon.avif

Points are in a 1920x1080 frame of the artwork. The edges are snapped to the strongest vertical step
in the Day picture; make-dynamic.sh lines the others up with it. Emerald Waves shares the dome and front
edges; its upper strands are light with no edge of their own, so they need none here.
edges.png: 1024 columns, 4 rows (dome, front, fold, thin sheet), each value the
edge's height in the frame divided by 1.5 (the dome leaves the frame at the foot), as 16 bits in red (high) and green (low).
"""
import sys

import numpy as np
from PIL import Image, ImageDraw

W, H, N = 1920, 1080, 1024

DOME = [(0, 1560), (400, 1420), (600, 1220), (730, 1080), (800, 1003), (900, 903), (1000, 820), (1100, 746), (1200, 683),
        (1300, 627), (1400, 581), (1500, 544), (1628, 510), (1700, 494), (1800, 480), (1920, 470)]
FRONT = [(0, 787), (100, 777), (200, 760), (300, 740), (400, 713), (500, 680), (600, 642), (700, 600),
         (800, 558), (900, 521), (1000, 491), (1100, 465), (1200, 450), (1300, 444), (1400, 452), (1500, 470),
         (1628, 510), (1920, 640)]
FOLD = [(0, 790), (100, 764), (200, 735), (300, 697), (400, 648), (500, 587), (560, 548), (640, 492),
        (700, 452), (800, 384), (900, 320), (1000, 261), (1100, 209), (1200, 167), (1300, 137), (1400, 119),
        (1480, 114), (1600, 120), (1700, 135), (1800, 161), (1920, 198)]
THIN = [(0, 668), (100, 640), (200, 622), (300, 606), (400, 588), (500, 559), (600, 518), (640, 494),
        (700, 452), (1920, 198)]
def curve(pts):
    """Monotone cubic through the points (Fritsch-Carlson), so no edge overshoots between them."""
    x, y = (np.array(v, dtype=float) for v in zip(*pts))
    h = np.diff(x)
    d = np.diff(y) / h
    m = np.concatenate(([d[0]], np.zeros(len(d) - 1), [d[-1]]))
    for k in range(1, len(d)):
        if d[k - 1] * d[k] > 0:
            w1, w2 = 2 * h[k] + h[k - 1], h[k] + 2 * h[k - 1]
            m[k] = (w1 + w2) / (w1 / d[k - 1] + w2 / d[k])
    xs = np.arange(W, dtype=float)
    k = np.clip(np.searchsorted(x, xs, side='right') - 1, 0, len(d) - 1)
    t = (xs - x[k]) / h[k]
    return ((1 + 2 * t) * (1 - t) ** 2 * y[k] + t * (1 - t) ** 2 * h[k] * m[k]
            + t * t * (3 - 2 * t) * y[k + 1] + t * t * (t - 1) * h[k] * m[k + 1])


def snap(c, lum, reach=7, lo=0, hi=W):
    """Move the curve to the strongest vertical step within reach px, then smooth the offsets."""
    g = np.abs(np.diff(lum, axis=0))
    off = np.full(W, np.nan)
    for x in range(lo, hi):
        y = int(round(c[x]))
        if reach + 1 < y < H - reach - 2:
            win = g[y - reach:y + reach + 1, x]
            if win.max() > 0.012:
                off[x] = (y - reach + int(win.argmax()) + 0.5) - c[x]
    ok = ~np.isnan(off)
    if ok.sum() < 50:
        return c
    full = np.interp(np.arange(W), np.arange(W)[ok], off[ok])
    k = 41
    pad = np.pad(full, k // 2, mode='edge')
    med = np.array([np.median(pad[i:i + k]) for i in range(W)])
    smooth = np.convolve(np.pad(med, k // 2, mode='edge'), np.ones(k) / k, mode='valid')
    fade = np.clip(np.minimum(np.arange(W) - lo, hi - 1 - np.arange(W)) / 40 + 1, 0, 1)
    return c + smooth * fade


def strands(day):
    """The four drawn lines of the Day picture: dome, front, fold, thin sheet (y for each of 1920 columns)."""
    lum = np.asarray(day.convert('L').resize((W, H), Image.LANCZOS), float) / 255
    dome = snap(curve(DOME), lum, lo=740)
    front = snap(curve(FRONT), lum, hi=1600)
    fold = snap(curve(FOLD), lum, reach=6)
    thin = snap(curve(THIN), lum, reach=6, hi=600)
    thin[630:] = fold[630:]     # the sheet goes behind the fold here
    return dome, front, fold, thin


def main():
    # 2 px above each drawn line, so a strand's rim travels with the strand it belongs to
    rows = [c - 2 for c in strands(Image.open(sys.argv[1]))]
    # Where a strand is hidden its edge runs on below the one in front, smoothly: reveal.frag treats that
    # as no height, and a clamp here would put a corner into the moving outline.
    out = np.zeros((len(rows), N, 3), np.uint8)
    for r, c in enumerate(rows):
        v = np.interp((np.arange(N) + 0.5) / N * W - 0.5, np.arange(W), c) / H
        q = np.round(np.clip(v / 1.5, 0, 1) * 65535).astype(np.uint32)
        out[r, :, 0], out[r, :, 1] = q >> 8, q & 255
    Image.fromarray(out, 'RGB').save(sys.argv[2])
    if len(sys.argv) > 3:
        im = Image.open(sys.argv[1]).convert('RGB').resize((W, H), Image.LANCZOS)
        d = ImageDraw.Draw(im)
        for c, col in zip(rows, ('#ff0000', '#ffff00', '#ff00ff', '#0000ff')):
            d.line([(x, c[x]) for x in range(W)], fill=col, width=1)
        im.save(sys.argv[3])


if __name__ == '__main__':
    main()
