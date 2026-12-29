#!/usr/bin/env python3
# relight-frames.py DIR
#
# Makes the last four pictures of the Ribbon dynamic wallpaper from the lined-up ones (DIR/Emerald-fitted.png and so
# on, by fit-frames.py): Sunrise and Morning from Morning, Afternoon from Day, Night from Emerald. The art stays as it
# is; only the light changes. Sunrise and Afternoon go toward the colours of real light at those times (researched
# 21 Dec 2026):
#   Sunrise   (sun 0-6 degrees up, about 2000-3000 K): orange-gold at the horizon, a pink-peach band above it,
#             pale blue-lavender higher up; cleaner than sunset, which has more particles in the air (NOAA SPC,
#             "The Colors of Sunset and Twilight"; Wikipedia "Color temperature", "Golden hour").
#   Afternoon (about 4500 K, falling to about 3500 K at golden hour): honey-gold near the horizon, warm white
#             above, golden edges on lit surfaces.
# What takes the new light is chosen by the drawn lines, never by colour alone, which leaves smudges: the sky above
# the ribbon, and the grey shape close under its rim, take it at their own brightness; the ribbon keeps its green up to
# the left edge. The evening picture's glow, blurred so none of its edges show, adds the warm light. Night is Emerald
# Waves with a dark blue sky and a cooler grey shape.
#
# Sizes in here are in pixels of the 1672x941 originals. Needs opencv-python, numpy and Pillow.
import importlib.util
import pathlib
import sys

import cv2
import numpy as np
from PIL import Image

sys.dont_write_bytecode = True
spec = importlib.util.spec_from_file_location("fit_frames", pathlib.Path(__file__).resolve().parent / "fit-frames.py")
frames = importlib.util.module_from_spec(spec)
spec.loader.exec_module(frames)
edges, W, H = frames.edges, frames.W, frames.H

K = W / 1672 / edges.SIZE                                     # pixels here for one of the original


def lin(x):
    return np.where(x <= 0.04045, x / 12.92, ((x + 0.055) / 1.055) ** 2.4).astype(np.float32)


def gam(x):
    x = np.clip(x, 0, 1)
    return np.where(x <= 0.0031308, 12.92 * x, 1.055 * x ** (1 / 2.4) - 0.055).astype(np.float32)


def colour(h):
    return lin(np.array([int(h[i:i + 2], 16) for i in (5, 3, 1)], np.float32) / 255)  # BGR, linear


def luma(x):
    return (0.0722 * x[..., 0] + 0.7152 * x[..., 1] + 0.2126 * x[..., 2])[..., None]


def soft(x):
    x = np.clip(x, 0, 1)
    return x * x * (3 - 2 * x)


class Areas:
    """Where the sky, the ribbon and the grey shape are, from the lines in Emerald Waves (all pictures have them)."""
    def __init__(self, emerald):
        dome, front, fold = ((np.interp((np.arange(W) + .5) * edges.W / W - .5, np.arange(edges.W), c) + .5) * H / edges.H - .5
                             for c in edges.lines(emerald))
        # Where each pixel is in the original picture, and how far it is below each line there.
        self.x = ((edges.LEFT + (np.arange(W) + .5) / W * edges.SIZE) * 1672)[None].astype(np.float32)
        self.y = ((edges.TOP + (np.arange(H) + .5) / H * edges.SIZE) * 941)[:, None].astype(np.float32)
        row = np.arange(H)[:, None]
        self.below_dome = ((row - dome) / K).astype(np.float32)
        self.below_front = ((row - front) / K).astype(np.float32)
        self.below_top = np.maximum(self.below_front, self.below_dome)         # the ribbon's edge, then the grey curve
        end = int(np.argmin(abs(self.x[0] - 600)))            # past here the light fold fades: it goes on straight
        slope = (fold[end] - fold[end - 200]) / 200
        fold = np.where(np.arange(W) > end, fold[end] + (np.arange(W) - end) * slope, fold)
        self.below_fold = ((row - fold) / K).astype(np.float32)
        self.sky = np.minimum(np.clip(-self.below_front - 1, 0, 2) / 2, np.clip(-self.below_dome, 0, 1))   # up to the grey curve's own rim
        self.grey = np.clip(self.below_dome - 1, 0, 2) / 2


def blur(img, size):
    """A wide blur, worked out on a small copy."""
    small = cv2.resize(img, None, fx=.25, fy=.25, interpolation=cv2.INTER_AREA)
    return cv2.resize(cv2.GaussianBlur(small, (0, 0), size * K / 4), (W, H), interpolation=cv2.INTER_CUBIC)


def relight(base, evening, at, stops, sun_x, strength, lift, rim_gain, rim_col, ribbon_warm):
    base = lin(base)
    top, low = gam(base).max(-1), gam(base).min(-1)
    pale = 1 - np.clip(((top - low) / np.maximum(top, 1e-4) - 0.10) / 0.25, 0, 1)
    near = np.exp(-np.clip(at.below_dome, 0, None) / 70)      # the grey shape is lit close to its rim
    neutral = (cv2.GaussianBlur(pale, (0, 0), 3 * K) * (at.sky + at.grey * near * .45))[..., None]
    lit_by_sun = np.exp(-((at.x / 1672 - sun_x) / 0.65) ** 2)[..., None]
    cols = np.stack([colour(c) for _, c in stops])
    target = np.stack([np.interp(at.y[:, 0] / 941, [p for p, _ in stops], cols[:, c]) for c in range(3)], 1)[:, None].astype(np.float32)
    a = neutral * lit_by_sun * strength
    out = base * (1 - a) + target * (luma(base) / luma(target)) * lift * a
    out *= (1 - neutral) * np.array(ribbon_warm, np.float32) + neutral
    shine = at.sky + at.grey * near * .8 + (1 - np.clip(at.sky + at.grey, 0, 1)) * .12
    out += blur(np.clip(lin(evening) - base, 0, None), 30) * shine[..., None] * np.array(rim_col, np.float32) * rim_gain
    return gam(out)


def green_corner(img, at):
    """The morning sun turns the ribbon beige at the left edge. Give it the green its middle has at the same brightness."""
    ribbon = np.clip(at.below_front, 0, 1) * np.clip(-at.below_dome, 0, 2) / 2      # from its bright rim on
    lab = cv2.cvtColor(img, cv2.COLOR_BGR2LAB)
    model = (ribbon > .99) & (at.x > 520) & (at.x < 760)
    light, found = np.arange(26) * 4 + 2, np.clip(lab[..., 0] / 4, 0, 25).astype(int)[model]
    enough = np.bincount(found, minlength=26) > 60 * K * K
    amount = (ribbon * soft((600 - at.x) / 600) ** .6 * .85).astype(np.float32)
    want = []
    for c, more in ((1, 0), (2, 3)):
        typical = np.array([np.median(lab[..., c][model][found == n]) for n in light[enough] // 4])
        typical = np.convolve(np.pad(typical, 1, "edge"), [.25, .5, .25], "valid")
        want.append(np.interp(lab[..., 0], light[enough], typical).astype(np.float32) + more)
    for c, w in zip((1, 2), want):
        lab[..., c] += amount * (w - lab[..., c])
    lab[..., 0] *= 1 - .18 * amount
    return np.clip(cv2.cvtColor(lab, cv2.COLOR_LAB2BGR), 0, 1)


def green_fold(sunrise, morning, at):
    """Under the light fold, sunrise colours on green leave a blotch: that strip is Morning's, slightly warmer."""
    strip = soft((at.below_fold + 2) / 7) * np.clip(2 - at.below_front, 0, 2) / 2 * np.clip((760 - at.x) / 260, 0, 1)
    warm = morning * np.array([.93, .985, 1.03], np.float32)
    return sunrise + (warm - sunrise) * strip[..., None]


def night(emerald, at):
    light = lin(emerald)
    sky = at.sky / (1 + (light[..., 1] / .045) ** 1.1)       # not where the ribbon glows
    navy = lin(np.array([.19, .085, .055], np.float32)) * (1 - .45 * at.y / 941)[..., None]
    out = light * (1 - .55 * sky[..., None]) + navy * sky[..., None]
    grey = (np.clip(at.below_dome - 1, 0, 3) / 3)[..., None]
    cool = light * .75 + light.mean(-1, keepdims=True) * np.array([.55, .27, .18], np.float32) * .6
    return gam(out + (cool - out) * grey)


def main():
    if len(sys.argv) != 2:
        sys.exit("usage: relight-frames.py DIR")
    folder = pathlib.Path(sys.argv[1])

    def load(name):
        img = cv2.imread(str(folder / f"{name}-fitted.png"), cv2.IMREAD_UNCHANGED)
        if img is None or img.shape != (H, W, 3) or img.dtype != np.uint16:
            sys.exit(f"relight-frames: {name}-fitted.png must be there, {W}x{H} with 16 bits")
        return img.astype(np.float32) / 65535

    def save(name, img):
        cv2.imwrite(str(folder / f"{name}.png"), (np.clip(img, 0, 1) * 65535 + .5).astype(np.uint16))

    at = Areas(Image.fromarray((load("Emerald")[..., ::-1] * 255 + .5).astype(np.uint8)))
    save("Night", night(load("Emerald"), at))
    evening = load("Evening")
    save("Afternoon", relight(
        load("Day"), evening, at, [(0.0, "#EFE3CF"), (0.35, "#F4D9A8"), (0.62, "#F6C27A"), (1.0, "#F6C27A")],
        sun_x=0.15, strength=0.85, lift=1.04, rim_gain=0.9, rim_col=(0.15, 0.55, 0.85), ribbon_warm=(0.93, 1.0, 1.04)))
    morning = load("Morning")
    sunrise = relight(
        morning, evening, at, [(0.0, "#C9CFE0"), (0.22, "#E3C6D3"), (0.42, "#F7B39A"), (0.60, "#FF9F5A"), (1.0, "#FF9F5A")],
        sun_x=0.0, strength=0.9, lift=1.05, rim_gain=0.6, rim_col=(0.25, 0.55, 0.9), ribbon_warm=(0.96, 1.0, 1.02))
    morning = green_corner(morning, at)
    save("Morning", morning)
    save("Sunrise", green_fold(green_corner(sunrise, at), morning, at))


if __name__ == "__main__":
    main()
