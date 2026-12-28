#!/usr/bin/env python3
# bend-night.py NIGHT.png DAY.png OUT.png
#
# The Ribbon's own night picture is the same artwork as the daytime ones, drawn a little differently: its four
# lines (grey curve, lower edge, upper fold, thin sheet) run up to about 100 pixels beside Day's, so the evening
# and dawn blends would show two of each, and the opening's table of edges (../reveal/make-edges.py) would not
# fit. This bends the whole night picture until the four lines lie on Day's, with the smoothest map that does so
# (a thin plate), never a local tug. Colours are not touched. Pictures are 3840x2160.
# Needs opencv-python, numpy and Pillow.
import importlib.util
import pathlib
import sys

import cv2
import numpy as np
from PIL import Image

sys.dont_write_bytecode = True
spec = importlib.util.spec_from_file_location("make_edges", pathlib.Path(__file__).parent.parent / "reveal" / "make-edges.py")
edges = importlib.util.module_from_spec(spec)
spec.loader.exec_module(edges)

W, H, F = 3840, 2160, 2                                       # the lines are traced at 1920x1080
w, h = W // F, H // F
Poly = np.polynomial.Polynomial
# The night picture's lines, roughly; snapped to the picture below. Same order as edges.strands().
NIGHT = (
    [(0, 1560), (600, 1250), (746, 1079), (840, 962), (960, 846), (1080, 757), (1200, 686), (1320, 624), (1440, 575),
     (1560, 535), (1644, 509), (1740, 488), (1920, 466)],
    [(0, 787), (120, 776), (240, 757), (360, 727), (480, 688), (600, 643), (720, 594), (840, 546), (960, 502), (1080, 468),
     (1200, 449), (1290, 445), (1400, 453), (1520, 474), (1644, 509), (1920, 640)],
    [(0, 787), (120, 760), (240, 716), (360, 656), (480, 588), (580, 535), (720, 440), (840, 350), (960, 263), (1080, 195),
     (1200, 145), (1320, 115), (1440, 106), (1560, 114), (1680, 136), (1800, 165), (1920, 195)],
    [(0, 668), (120, 635), (240, 613), (360, 593), (480, 565), (540, 549), (584, 532), (640, 494), (1920, 195)])
# Where each line stands clear of the others (Day and night), and the two points where lines meet: the thin sheet
# goes behind the fold, the lower edge behind the grey curve.
CLEAR = (((750, 1919), (765, 1919)), ((0, 1590), (0, 1600)), ((200, 1919), (200, 1919)), ((0, 550), (0, 535)))
MEET = np.array([[632., 500.], [1628., 509.]]), np.array([[582., 535.], [1644., 508.]])


def lines_of(img, guess, clear):
    """The four lines near their guessed paths, at 1920x1080, as smooth curves y(x)."""
    lum = cv2.cvtColor(cv2.resize(img, (w, h), interpolation=cv2.INTER_AREA), cv2.COLOR_BGR2GRAY).astype(float) / 255
    lum = np.sqrt(lum)                                        # the night is dark: lift it, so its lines count
    out = []
    for c, (lo, hi) in zip(guess, clear):
        for reach in (6, 4):
            c = edges.snap(c, lum, reach=reach, lo=lo, hi=hi + 1)
        x = np.arange(lo, hi + 1)
        p = Poly.fit(x, c[x], 11)
        ok = abs(p(x) - c[x]) < 1.5
        out.append(Poly.fit(x[ok], c[x][ok], 11))
    return out


class Plate:
    """The least bent map through the points; soft: how much it may pass beside each."""
    def __init__(self, to, fro, soft):
        self.to, n = to / w, len(to)
        a = np.zeros((n + 3, n + 3))
        a[:n, :n] = self.bump(self.to) + np.diag(soft)
        a[:n, n:] = np.c_[np.ones(n), self.to]
        a[n:, :n] = a[:n, n:].T
        self.c = np.linalg.solve(a, np.vstack([fro - to, np.zeros((3, 2))]))

    def bump(self, p):
        r = ((p[:, None] - self.to[None]) ** 2).sum(2)
        return r * np.log(r + 1e-12) / 2

    def __call__(self, p):
        q = p / w
        return p + self.bump(q) @ self.c[:-3] + np.c_[np.ones(len(q)), q] @ self.c[-3:]


def nearest(curve, lo, hi, p):
    """For each point the one on the curve that is closest to it."""
    x = np.linspace(lo, hi, 4000)
    c = np.c_[x, curve(x)]
    return c[((p[:, None] - c[None]) ** 2).sum(2).argmin(1)]


def least_bend(day, night):
    """Day's layout to the night picture's. The points on a line may slide along it, the meeting points may not."""
    xs = [np.arange(lo, hi + 1, 45.) for (lo, hi), _ in CLEAR]
    to = [np.c_[x, d(x)] for x, d in zip(xs, day)]
    bx, by = np.linspace(0, w - 1, 14), np.linspace(0, h - 1, 9)
    rims = [np.c_[bx, 0 * bx], np.c_[bx, 0 * bx + h - 1], np.c_[0 * by, by], np.c_[0 * by + w - 1, by]]
    marks, goal = MEET
    points = np.vstack([*to, *rims, marks])
    # Start from the corners and the meeting points alone, then let the lines take hold, softly at first.
    corners = np.array([[0, 0], [w - 1, 0], [0, h - 1], [w - 1, h - 1.]])
    plate = Plate(np.vstack([corners, marks]), np.vstack([corners, goal]), np.full(6, 1e-6))
    for hold in np.geomspace(3e-2, 1.5e-3, 60):
        soft = np.r_[np.full(sum(map(len, to)), hold), np.full(sum(map(len, rims)), max(hold, 3e-3)), np.full(2, 3e-3)]
        now, k, new = plate(points), 0, []
        for t, n, (_, clear) in zip(to, night, CLEAR):
            new.append(nearest(n, *clear, now[k:k + len(t)]))
            k += len(t)
        for r, axis in zip(rims, (1, 1, 0, 0)):               # border points slide along their border
            part = now[k:k + len(r)].copy()
            part[:, axis] = r[:, axis]
            new.append(part)
            k += len(r)
        plate = Plate(points, np.vstack([*new, goal]), soft)
    return plate


def main():
    if len(sys.argv) != 4:
        sys.exit("usage: bend-night.py NIGHT DAY OUT")
    img, sunny = cv2.imread(sys.argv[1]), cv2.imread(sys.argv[2])
    if img is None or sunny is None or img.shape[:2] != (H, W):
        sys.exit("bend-night: the pictures must be there and 3840x2160")
    day_guess = [c.copy() for c in edges.strands(Image.open(sys.argv[2]))]
    day = lines_of(sunny, day_guess, [c[0] for c in CLEAR])
    night = lines_of(img, [edges.curve(p) for p in NIGHT], [c[1] for c in CLEAR])
    plate = least_bend(day, night)

    step = 16
    gx, gy = np.meshgrid(np.arange(0, w + step, step, dtype=float), np.arange(0, h + step, step, dtype=float))
    m = plate(np.c_[gx.ravel(), gy.ravel()]).reshape(*gx.shape, 2)
    k = np.linalg.det(np.stack([np.gradient(m, step, axis=1), np.gradient(m, step, axis=0)], -1))
    print(f"moved up to {np.hypot(m[..., 0] - gx, m[..., 1] - gy).max() * F:.0f} pixels, stretched {k.min():.2f} to {k.max():.2f}")
    big = np.meshgrid(np.arange(W, dtype=np.float32), np.arange(H, dtype=np.float32))
    at = [g / (step * F) for g in big]
    move = [cv2.remap((m[..., i] - g).astype(np.float32) * F, *at, cv2.INTER_CUBIC, borderMode=cv2.BORDER_REPLICATE)
            for i, g in enumerate((gx, gy))]
    out = cv2.remap(img, big[0] + move[0], big[1] + move[1], cv2.INTER_LANCZOS4, borderMode=cv2.BORDER_REPLICATE)
    now = lines_of(out, day_guess, [c[0] for c in CLEAR])
    worst = [max(abs(n(np.arange(*c[0])) - d(np.arange(*c[0])))) * F for n, d, c in zip(now, day, CLEAR)]
    print("Night: lines within " + ", ".join(f"{v:.1f}" for v in worst) + " pixels of Day's")
    cv2.imwrite(sys.argv[3], out)
    if max(worst) > 5:
        sys.exit("bend-night: the night picture does not line up")


if __name__ == "__main__":
    main()
