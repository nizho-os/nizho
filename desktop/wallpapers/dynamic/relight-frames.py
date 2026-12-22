#!/usr/bin/env python3
# relight-frames.py MORNING DAY EVENING OUTDIR
#
# Makes the Sunrise and Afternoon pictures of the Ribbon dynamic wallpaper from the lined-up Morning, Day and
# Evening pictures (same size, already aligned by align-frames.py). The art stays as it is; only the light
# changes, toward the colours of real light at those times (researched 21 Dec 2026):
#   Sunrise   (sun 0-6 degrees up, about 2000-3000 K): orange-gold at the horizon, a pink-peach band above it,
#             pale blue-lavender higher up; cleaner than sunset, which has more particles in the air (NOAA SPC,
#             "The Colors of Sunset and Twilight"; Wikipedia "Color temperature", "Golden hour").
#   Afternoon (about 4500 K, falling to about 3500 K at golden hour): honey-gold near the horizon, warm white
#             above, golden edges on lit surfaces.
# The sky and the grey shape (the low-saturation parts) take the target colour at their own brightness, most
# on the sun's side; the green ribbons keep their colour with a slight warm shift; the evening picture's glow,
# blurred so none of its edges show, adds the warm light on the edges.
#
# Writes OUTDIR/Sunrise.png and OUTDIR/Afternoon.png. Needs opencv-python and numpy.
import sys

import cv2
import numpy as np


def lin(x):
    return np.where(x <= 0.04045, x / 12.92, ((x + 0.055) / 1.055) ** 2.4)


def gam(x):
    return np.where(x <= 0.0031308, 12.92 * x, 1.055 * np.clip(x, 0, None) ** (1 / 2.4) - 0.055)


def hexlin(h):
    return lin(np.array([int(h[i:i + 2], 16) for i in (5, 3, 1)], np.float32) / 255)  # BGR, linear


def luma(x):
    return (0.0722 * x[..., 0] + 0.7152 * x[..., 1] + 0.2126 * x[..., 2])[..., None]


def load(path):
    img = cv2.imread(path)
    if img is None:
        sys.exit(f"relight-frames: cannot read {path}")
    return lin(img.astype(np.float32) / 255)


def relight(base, glow_from, stops, sun_x, strength, lift, rim_gain, rim_col, ribbon_warm):
    h, w, _ = base.shape
    sat = cv2.cvtColor((gam(base) * 255).clip(0, 255).astype(np.uint8), cv2.COLOR_BGR2HSV)[..., 1] / 255.0
    neutral = cv2.GaussianBlur((1 - np.clip((sat - 0.10) / 0.25, 0, 1)).astype(np.float32), (0, 0), 3)[..., None]
    side = np.exp(-((np.linspace(0, 1, w, dtype=np.float32)[None, :, None] - sun_x) / 0.65) ** 2)
    ys = np.linspace(0, 1, h, dtype=np.float32)
    cols = np.stack([hexlin(c) for _, c in stops])
    ramp = np.stack([np.interp(ys, [p for p, _ in stops], cols[:, c]) for c in range(3)], 1)[:, None, :]
    target = np.broadcast_to(ramp, base.shape)
    lit = target * (luma(base) / luma(target).clip(1e-4)) * lift
    a = neutral * side * strength
    out = base * (1 - a) + lit * a
    out = out * (1 - neutral) * np.array(ribbon_warm, np.float32) + out * neutral
    glow = cv2.GaussianBlur(np.clip(glow_from - base, 0, None), (0, 0), 30)
    out = out + glow * np.array(rim_col, np.float32) * rim_gain
    return (np.clip(gam(np.clip(out, 0, 1)), 0, 1) * 255 + 0.5).astype(np.uint8)


def main():
    if len(sys.argv) != 5:
        sys.exit("usage: relight-frames.py MORNING DAY EVENING OUTDIR")
    morning, day, evening = (load(p) for p in sys.argv[1:4])
    if not morning.shape == day.shape == evening.shape:
        sys.exit("relight-frames: the three pictures must be the same size (line them up first)")
    out = sys.argv[4]
    cv2.imwrite(f"{out}/Sunrise.png", relight(
        morning, evening, [(0.0, "#C9CFE0"), (0.22, "#E3C6D3"), (0.42, "#F7B39A"), (0.60, "#FF9F5A"), (1.0, "#FF9F5A")],
        sun_x=0.0, strength=0.9, lift=1.05, rim_gain=0.6, rim_col=(0.25, 0.55, 0.9), ribbon_warm=(0.96, 1.0, 1.02)))
    cv2.imwrite(f"{out}/Afternoon.png", relight(
        day, evening, [(0.0, "#EFE3CF"), (0.35, "#F4D9A8"), (0.62, "#F6C27A"), (1.0, "#F6C27A")],
        sun_x=0.15, strength=0.85, lift=1.04, rim_gain=0.9, rim_col=(0.15, 0.55, 0.85), ribbon_warm=(0.93, 1.0, 1.04)))


if __name__ == "__main__":
    main()
