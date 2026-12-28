#!/usr/bin/env python3
"""The approved picture of the Nizho screen saver, drawn slowly with numpy. It is what
nizho-screen-saver-view is compared with (scripts/test-screen-saver-frames.py); it is not installed.

A 28 s loop: the mark stays 0-8, leaves 8-14, colours only 14-20, returns 20-28, each face a
little after the last. Needs numpy, Pillow and rsvg-convert.

Usage: reference.py SECONDS FILE.png [--size WxH] [--no-dither]
"""
import io, math, subprocess, sys
import numpy as np
from PIL import Image

S = 28
W, H = 1920, 1200
SIZE = .46                                   # mark height as a share of min(height, 0.75 width)
BX, BY, BW, BH = 38, 36, 462, 408            # the mark inside its own 560 x 452 space
PAD = 6

# The four faces of the mark, in its own space. Each runs a little under the next, so no gaps show.
# main.cpp has the same outlines.
FACES = {
    'under': 'M100,104 C148,142 160,180 160,216 L160,312 C166,292 184,281 206,281 C262,281 340,352 392,398 C408,412 424,424 437,431 C412,405 368,350 322,276 C270,206 200,120 100,104 Z',
    'left':  'M38,130 C38,120 40,112 43,106 C76,100 120,104 142,130 C154,154 160,182 160,216 L160,318 C160,384 104,430 38,438 Z',
    'top':   'M43,106 C58,64 100,36 152,36 C236,36 290,84 322,160 C348,222 362,290 384,352 C396,386 414,414 437,431 C404,398 366,346 322,292 C262,218 168,120 43,106 Z',
    'right': 'M324,107 L358,107 C438,107 500,166 500,240 L500,444 C474,444 454,439 437,431 C412,412 392,388 378,348 L384,352 C368,300 368,190 324,107 Z',
}
ORDER = ('right', 'left', 'under', 'top')


def hexc(s): return np.array([int(s[i:i+2], 16) for i in (1, 3, 5)], float) / 255
def lin(c): return np.where(c <= .04045, c / 12.92, ((c + .055) / 1.055) ** 2.4)
def srgb(c): c = np.clip(c, 0, 1); return np.where(c <= .0031308, c * 12.92, 1.055 * c ** (1 / 2.4) - .055)


C = {k: lin(hexc(v)).astype(np.float32) for k, v in dict(
    night='#040916', deep='#0b2656', mid='#1b5098', bright='#3f93d8', sky='#8cc4ea', amber='#f0953f', gold='#ffd08a',
    cream='#fff0d2', post='#13213f', post2='#2d5288', rust='#6b3517').items()}


def ease(a, b, x): x = min(max((x - a) / (b - a), 0), 1); return x * x * x * (x * (6 * x - 15) + 10)


def shown(s, i):                             # i = order of the face
    d = .5 * i; return 1 - ease(8 + d, 12.5 + d, s) + ease(20 + d, 26 + d, s)


WARM = {'amber', 'rust', 'gold', 'cream'}


def field(x, y, t, base, lights):
    col = np.broadcast_to(base, x.shape + (3,)).astype(np.float32).copy()
    for name, amount, size, k, ph, cx, cy, rx, ry, tilt in lights:
        a = 2 * math.pi * (k * t + ph); u = x - cx - rx * math.cos(a); v = y - cy - ry * math.sin(a)
        r = tilt + .22 * math.sin(a); c, s = math.cos(r), math.sin(r)
        d = ((c * u + s * v) / size) ** 2 + ((c * v - s * u) / (size * .5)) ** 2
        if name in WARM:                     # blue goes dark first, then warm: no purple rim
            col *= 1 - (min(1, amount * 1.1) * np.exp(-(d / 2.1) ** 1.3))[..., None].astype(np.float32) * np.array([.93, .95, .985], np.float32)
        g = (amount * np.exp(-d))[..., None].astype(np.float32)
        col += (C[name] - col) * g
    return col


def big(f, w, h): return np.stack([np.asarray(Image.fromarray(f[..., i]).resize((w, h), Image.BICUBIC)) for i in range(3)], -1)


BACK = [('deep', 1, .75, 1, .10, .45, .5, .45, .30, -.5), ('mid', .85, .52, -1, .35, .5, .45, .50, .40, -.6),
        ('bright', .62, .34, 1, .62, .5, .4, .46, .42, -.7), ('rust', .7, .50, -1, .80, .55, .6, .50, .42, -.4),
        ('amber', .72, .30, -1, .84, .55, .58, .50, .42, -.5), ('gold', .55, .15, -1, .87, .55, .56, .48, .40, -.5)]
FACE = {  # light positions in the mark's own box, so the light really crosses each face
    'right': ('post', [('post2', .95, .7, 1, .2, .8, .5, .3, .5, -.5), ('mid', .8, .5, -1, .5, .8, .5, .3, .5, -.5), ('amber', .85, .30, 1, .05, .82, .5, .25, .55, -.4)]),
    'left':  ('post', [('post2', .95, .7, -1, .1, .15, .55, .3, .5, -.5), ('mid', .8, .5, 1, .4, .15, .5, .3, .5, -.5), ('gold', .6, .24, -1, .7, .14, .5, .25, .55, -.4)]),
    'under': ('deep', [('rust', .95, .6, 1, .0, .5, .6, .4, .3, -.6), ('amber', .85, .28, 1, .3, .5, .65, .42, .3, -.7)]),
    'top':   ('mid', [('bright', 1, .6, 1, .0, .45, .4, .45, .4, -.7), ('sky', .85, .3, 1, .1, .45, .4, .42, .4, -.7), ('amber', .92, .32, -1, .45, .45, .4, .46, .42, -.7), ('cream', .85, .17, -1, .5, .45, .4, .44, .40, -.7)]),
}


def geometry(w, h):
    """Scale of the mark, the size of its box in pixels and the box's top left corner."""
    k = min(h, .75 * w) * SIZE / BH
    cw, ch = int(BW * k) + 2 * PAD, int(BH * k) + 2 * PAD
    return k, cw, ch, (w - cw) // 2, (h - ch) // 2


_m = {}


def mask(n, kind, w, h):
    if (n, kind, w, h) not in _m:
        k, cw, ch = geometry(w, h)[:3]
        # The light line along each face is 2.2 px on a 1920x1200 screen and grows with the mark.
        width = 2.2 / (1200 * SIZE / BH)
        st = 'fill="#fff"' if kind == 'fill' else f'fill="none" stroke="#fff" stroke-width="{width:.4f}"'
        svg = f'<svg xmlns="http://www.w3.org/2000/svg" width="{cw}" height="{ch}"><rect width="100%" height="100%"/><g transform="translate({PAD - BX * k},{PAD - BY * k}) scale({k})"><path d="{FACES[n]}" {st}/></g></svg>'
        png = subprocess.run(['rsvg-convert'], input=svg.encode(), capture_output=True, check=True).stdout
        _m[n, kind, w, h] = np.asarray(Image.open(io.BytesIO(png)).convert('L'), np.float32)[..., None] / 255
    return _m[n, kind, w, h]


def frame(sec, w=W, h=H, dither=True):
    t = sec / S; q = 8; yy, xx = np.mgrid[0:h // q, 0:w // q].astype(np.float32); p = max(shown(sec, i) for i in range(4))
    img = big(field((xx + .5) * q / w, (yy + .5) * q / h, t, C['night'], BACK), w, h) * (1 - .62 * p)   # colours step back for the mark
    if p > 0:
        _, cw, ch, ox, oy = geometry(w, h)
        yy, xx = np.mgrid[0:ch // 4, 0:cw // 4].astype(np.float32); x, y = xx / (cw // 4), yy / (ch // 4); box = img[oy:oy + ch, ox:ox + cw]
        for i, n in enumerate(ORDER):
            a = shown(sec, i)
            if a <= 0: continue
            f = big(field(x, y, t, C[FACE[n][0]], FACE[n][1]), cw, ch) * (1 + .45 * mask(n, 'line', w, h)); m = mask(n, 'fill', w, h) * a
            box *= 1 - m; box += f * m
    o = srgb(img) * 255
    if dither:                               # triangular noise, moved every frame
        rng = np.random.default_rng(3); noise = (rng.random((h, w, 1), np.float32) - rng.random((h, w, 1), np.float32)) * 1.1
        o = o + np.roll(noise, (int(sec * 977) % h, int(sec * 1361) % w), (0, 1))
    return (np.clip(o, 0, 255) + .5).astype(np.uint8)


if __name__ == '__main__':
    args = [a for a in sys.argv[1:] if a != '--no-dither']
    size = (W, H)
    if '--size' in args:
        i = args.index('--size'); size = tuple(int(v) for v in args[i + 1].split('x')); del args[i:i + 2]
    if len(args) != 2:
        sys.exit(__doc__)
    Image.fromarray(frame(float(args[0]), *size, dither='--no-dither' not in sys.argv)).save(args[1])
