#!/usr/bin/env python3
"""Trace the ribbon's lines in Emerald Waves, and write the table reveal.frag needs (edges.png).

    python3 make-edges.py EMERALD.png edges.png [CHECK.png]     # EMERALD.png: the picture of emerald-waves.avif

Every Nizho Ribbon picture has these lines in the same place (dynamic/make-dynamic.sh lines the others up with
Emerald Waves), so one table serves all of them. The curves below are the lines as drawn, roughly; each is moved
onto the strongest step in the picture and smoothed. The light fold above the ribbon has no hard edge of its own,
so the opening does not need it, but dynamic/ uses it to line the pictures up.
edges.png: 1024 columns, 2 rows (grey curve, ribbon), each value the line's height in the frame divided by 1.5 (the
grey curve leaves the frame at the foot), as 16 bits in red (high) and green (low).
"""
import sys

import numpy as np
from PIL import Image, ImageDraw

W, H, N = 1920, 1080, 1024
# The part of the drawn pictures that ships: how far from the left and the top it starts, and how much is left.
LEFT, TOP, SIZE = 0.0075, 0.003, 0.985

# x, y in Emerald Waves as it is drawn (1672x941)
DOME = [(-20, 2050), (300, 1470), (500, 1165), (600, 1010), (646, 941), (719, 841), (778, 770), (838, 707), (897, 651),
        (957, 600), (1016, 559), (1076, 522), (1135, 492), (1195, 467), (1254, 448), (1314, 433), (1373, 422), (1433, 414),
        (1492, 409), (1552, 406), (1611, 407), (1692, 410)]
FRONT = [(-20, 676), (74, 668), (149, 658), (224, 643), (298, 624), (373, 601), (448, 576), (522, 548), (597, 518),
         (672, 487), (747, 458), (821, 433), (896, 413), (971, 400), (1045, 395), (1120, 399), (1195, 414), (1282, 443),
         (1450, 510), (1692, 625)]
FOLD = [(-20, 643), (40, 635), (80, 626), (120, 616), (160, 605), (200, 592), (240, 577), (280, 560), (320, 541), (360, 520),
        (400, 497), (440, 471), (480, 443), (520, 413), (560, 383), (600, 352), (640, 321), (700, 277), (1692, -200)]


def curve(pts):
    """Monotone cubic through the points (Fritsch-Carlson), so no edge overshoots between them."""
    x, y = (np.array(v, dtype=float) for v in zip(*pts))
    x, y = (x / 1672 - LEFT) / SIZE * W, (y / 941 - TOP) / SIZE * H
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


def snap(c, lum, lo, hi):
    """The curve moved onto the strongest step near it, as one smooth line; past lo and hi it keeps its drawn shape."""
    x = np.arange(lo, hi)
    for reach in (9, 4):
        step = np.arange(-reach, reach + 1)[:, None]
        rows = np.clip(np.round(c[x]).astype(int) + step, 0, H - 2)
        g = np.abs(lum[rows + 1, x] - lum[rows, x]) * np.exp(-(step / reach) ** 2)
        near = np.abs(step + reach - g.argmax(0)) <= 1
        off = ((rows + 0.5 - c[x]) * g * near).sum(0) / np.maximum((g * near).sum(0), 1e-9)
        ok = np.ones(len(x), bool)
        for _ in range(10):
            p = np.polynomial.Polynomial.fit(x[ok], off[ok], 9)
            miss = np.abs(p(x) - off)
            ok = miss < max(0.6, 2.5 * np.median(miss[ok]))
        c = c + p(np.clip(np.arange(W), lo, hi - 1))
    return c


def lines(emerald):
    """Grey curve, ribbon and light fold in the picture that ships: y for each of 1920 columns, of 1080 rows."""
    lum = np.sqrt(np.asarray(emerald.convert('L').resize((W, H), Image.LANCZOS), float) / 255)   # lifted: it is dark
    dome, front, fold = curve(DOME), curve(FRONT), curve(FOLD)
    foot, meet = np.argmin(np.abs(dome - H)) + 12, np.argmin(np.abs(dome - front))
    return snap(dome, lum, foot, W), snap(front, lum, 0, meet - 12), snap(fold, lum, 16, 700)


def main():
    # 2 px above each drawn line, so a strand's rim travels with the strand it belongs to
    rows = [c - 2 for c in lines(Image.open(sys.argv[1]))[:2]]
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
        for c, col in zip(rows, ('#ff0000', '#ffff00')):
            d.line([(x, c[x]) for x in range(W)], fill=col, width=1)
        im.save(sys.argv[3])


if __name__ == '__main__':
    main()
