#!/usr/bin/env python3
# fit-frames.py EMERALD MORNING DAY EVENING OUTDIR
#
# Each argument before OUTDIR is an original picture (1672x941); the same enlarged 4x must be beside it as
# OUTDIR/NAME-x4.png (Emerald, Morning, Day, Evening). Writes OUTDIR/NAME-fitted.png, 3840x2160, 16 bits.
#
# Emerald Waves is the wallpaper of the dark look and is not bent: it is only cut a little (../reveal/make-edges.py
# says how much). The three daytime pictures show the same ribbon in other light, drawn a few pixels beside it, so a
# blend would show every line twice. Each is moved onto Emerald's three lines with one smooth polynomial over the
# whole picture, never a local tug, so the drawn curves stay smooth. The enlarging shifts the colours a little;
# they are put back to the original's. Needs opencv-python, numpy and Pillow.
import importlib.util
import pathlib
import sys

import cv2
import numpy as np
from PIL import Image

sys.dont_write_bytecode = True
spec = importlib.util.spec_from_file_location("make_edges", pathlib.Path(__file__).resolve().parent.parent / "reveal" / "make-edges.py")
edges = importlib.util.module_from_spec(spec)
spec.loader.exec_module(edges)

W, H = 3840, 2160
BEND = .0004                                                  # how stiff the move is; higher bends less and fits worse


def read(path):
    img = cv2.imread(str(path))
    if img is None:
        sys.exit(f"fit-frames: cannot read {path}")
    return img


def true_colours(small, big):
    """The enlarged picture with the original's colours: only the slow differences are taken out."""
    off = small.astype(np.float32) - cv2.resize(big, small.shape[1::-1], interpolation=cv2.INTER_AREA).astype(np.float32)
    return big + cv2.resize(cv2.GaussianBlur(off, (0, 0), 10), big.shape[1::-1], interpolation=cv2.INTER_CUBIC)


def grid(w, h):
    """The pixel centres of a w x h picture as fractions of the frame."""
    x, y = np.meshgrid(np.arange(w, dtype=np.float32), np.arange(h, dtype=np.float32))
    return (x + .5) / w, (y + .5) / h


def sample(img, x, y, how=cv2.INTER_LINEAR):
    """img at the places x, y, which are fractions of the frame that ships."""
    h, w = img.shape[:2]
    return cv2.remap(img, ((edges.LEFT + x * edges.SIZE) * w - .5).astype(np.float32),
                     ((edges.TOP + y * edges.SIZE) * h - .5).astype(np.float32), how, borderMode=cv2.BORDER_REPLICATE)


def still(img):
    return lambda x, y: sample(img, x, y)


def outlines(img, blur):
    """How strong the edges are, compared with what is around them."""
    g = cv2.GaussianBlur(cv2.cvtColor(img, cv2.COLOR_BGR2GRAY), (0, 0), blur)
    m = cv2.magnitude(cv2.Sobel(g, 5, 1, 0), cv2.Sobel(g, 5, 0, 1))
    return m / (cv2.GaussianBlur(m, (0, 0), 22) + 1.5)


def terms(x, y, degree):
    u, v = x - .5, y - .5
    return np.stack([u ** a * v ** b for n in range(degree + 1) for a in range(n, -1, -1) for b in [n - a]], -1)


def stiffness(degree, bend):
    """Rows that hold the move back: the more it bends anywhere in the frame, the more it costs. In pixels, like the lines."""
    x, y = (v.ravel() for v in grid(16, 9))
    e, rows = .05, []
    at = lambda dx, dy: terms(x + dx * e, y + dy * e, degree)
    for second in (at(1, 0) - 2 * at(0, 0) + at(-1, 0), at(0, 1) - 2 * at(0, 0) + at(0, -1), (at(1, 1) - at(1, -1) - at(-1, 1) + at(-1, -1)) / 2):
        rows.append(second / e ** 2 * bend)
    rows = np.vstack([*rows, terms(x, y, degree) * .02])     # and, a little, how far it moves at all
    none = 0 * rows
    return np.vstack([np.hstack([rows * edges.W, none]), np.hstack([none, rows * edges.H])])


def inside(degree):
    """Rows for places on the frame's border: how far each moves inwards, and how far it may go the other way."""
    k = np.linspace(0, 1, 13)
    x, y = np.r_[k, k, 0 * k, 0 * k + 1], np.r_[0 * k, 0 * k + 1, k, k]
    f, across = terms(x, y, degree), np.repeat([0, 1], 26)[:, None]
    inwards = np.repeat([1, -1, 1, -1], 13)[:, None]
    room = np.repeat([edges.TOP * edges.H, (1 - edges.TOP - edges.SIZE) * edges.H,
                      edges.LEFT * edges.W, (1 - edges.LEFT - edges.SIZE) * edges.W], 13) / edges.SIZE
    return np.hstack([f * across * inwards * edges.W, f * (1 - across) * inwards * edges.H]), 2 - room


class Points:
    """Places along the three lines, each with the direction across the line. Pixels of a 1920x1080 frame."""
    def __init__(self, traced):
        self.traced = traced
        dome, front, fold = traced
        x = np.arange(edges.W)
        foot, meet = np.argmin(abs(dome - edges.H)), np.argmin(abs(dome - front))
        self.x, self.y, self.nx, self.ny, self.line = [], [], [], [], []
        for k, (c, lo, hi) in enumerate(((dome, foot + 12, edges.W - 30), (front, 30, meet - 20), (fold, 20, 730))):
            t = np.gradient(c)[lo:hi:8]
            n = np.hypot(t, 1)
            for to, new in zip((self.x, self.y, self.nx, self.ny, self.line), (x[lo:hi:8], c[lo:hi:8], -t / n, 1 / n, 0 * n + k)):
                to.append(new)
        self.x, self.y, self.nx, self.ny, self.line = (np.concatenate(v).astype(np.float32) for v in (self.x, self.y, self.nx, self.ny, self.line))

    def only(self, which):
        some = object.__new__(Points)
        for name in ("x", "y", "nx", "ny", "line"):
            setattr(some, name, getattr(self, name)[which])
        return some

    def across(self, edge, reach):
        """The edge strength across the line at each place, averaged a little along it. Steps of half a pixel."""
        s = np.arange(-reach, reach + .25, .5, np.float32)
        total = 0
        for o in (-7.5, -5, -2.5, 0, 2.5, 5, 7.5):
            px = self.x[:, None] + self.nx[:, None] * s + self.ny[:, None] * o
            py = self.y[:, None] + self.ny[:, None] * s - self.nx[:, None] * o
            total = total + edge((px + .5) / edges.W, (py + .5) / edges.H)
        return total

    def miss(self, goal, mine, reach, fold_reach, fine):
        """How far each line of the picture is from the goal's, and how alike the two look there. The light fold has a
        softer edge than the others: until the end (fine) it is looked at in a more blurred picture, with more around it, and
        further away."""
        off, alike = np.zeros((2, len(self.x)))
        for fold, soft, wide, reach in ((0, 0, 10, reach), (1, 0 if fine else 1, 10 if fine else 24, fold_reach)):
            which = (self.line == 2) == fold
            off[which], alike[which] = self.only(which).miss_one(goal[soft], mine[soft], reach, wide)
        return off, alike

    def miss_one(self, goal, mine, reach, wide):
        a, b = self.across(goal, wide), self.across(mine, wide + reach)
        a = a - a.mean(1, keepdims=True)
        a /= np.linalg.norm(a, axis=1, keepdims=True) + 1e-6
        n, score = a.shape[1], []
        for k in range(b.shape[1] - n + 1):
            part = b[:, k:k + n] - b[:, k:k + n].mean(1, keepdims=True)
            score.append((a * part).sum(1) / (np.linalg.norm(part, axis=1) + 1e-6))
        score = np.array(score)
        k = np.clip(score.argmax(0), 1, len(score) - 2)
        l, m, r = (score[k + d, np.arange(len(k))] for d in (-1, 0, 1))
        return (k + np.clip((l - r) / (2 * (l - 2 * m + r) - 1e-9), -.5, .5)) * .5 - reach, m


def fit(name, big, emerald, points):
    """The move that puts the picture's lines on Emerald's, as a function of the place in the frame."""
    c = np.zeros((2, 28))
    look = 0
    for degree, reach, fold_reach, size in ((3, 40, 40, 1), (3, 24, 40, 1), (3, 12, 40, 1), (4, 6, 40, 1), (5, 5, 30, 1), (6, 5, 20, 2), (6, 4, 12, 2),
                                            (6, 4, 8, 2), (6, 4, 7, 2), (6, 4, 5, 2)):
        fine = fold_reach < 10
        if size != look:
            look = size
            shape = (big.shape[1] // (4 // size), big.shape[0] // (4 // size))
            goal, mine = ([outlines(cv2.resize(i, shape, interpolation=cv2.INTER_AREA), b) for b in (1.3, 3 * size)] for i in (emerald, big))
        used = (degree + 1) * (degree + 2) // 2

        def moved(img):
            def at(x, y):
                t = terms(x, y, degree)
                return sample(img, x + t @ c[0, :used], y + t @ c[1, :used])
            return at
        off, alike = points.miss([still(g) for g in goal], [moved(m) for m in mine], reach, fold_reach, fine)
        f = terms((points.x + .5) / edges.W, (points.y + .5) / edges.H, degree)
        a = np.hstack([f * (points.nx * edges.W)[:, None], f * (points.ny * edges.H)[:, None]])    # pixels across the line
        now = a @ np.r_[c[0, :used], c[1, :used]]
        weight = np.where(points.line == 2, 1, 2 if size == 2 else 1) * (alike > .55)
        w = weight
        hold = stiffness(degree, BEND)
        rim, out_of = inside(degree)
        pull = np.zeros(len(rim))
        for _ in range(15):
            sol = np.linalg.lstsq(np.vstack([a * w[:, None], hold, rim * pull[:, None]]), np.r_[(now + off) * w, np.zeros(len(hold)), out_of * pull], rcond=None)[0]
            w = weight / np.maximum(1, abs(a @ sol - now - off) / (1 if size == 2 else 8))     # what fits badly counts less
            pull = np.where(rim @ sol < out_of, 3., pull)     # reaches past the original there: hold it on its border
        c[:] = 0
        c[0, :used], c[1, :used] = sol[:used], sol[used:]
    # What is left is a pixel or two, where the drawings themselves differ. Take it out along each line, faded away from it.
    off, alike = points.miss([still(g) for g in goal], [moved(m) for m in mine], 6, 6, True)
    left = []
    for k, line in enumerate(points.traced):
        on = (points.line == k) & (alike > .5) & (abs(off) < 3)
        px, dy = points.x[on], off[on] / points.ny[on]
        lo, hi = px.min(), px.max()
        rest = np.polynomial.Polynomial.fit(px, dy, 9)(np.clip(np.arange(edges.W), lo, hi))
        lo, hi = lo if lo > 60 else -60, hi if hi < edges.W - 60 else edges.W + 60       # up to the frame's border, or fading out
        fade = np.clip(np.minimum(np.arange(edges.W) - lo + 60, hi + 60 - np.arange(edges.W)) / 60, 0, 1)
        left.append((line, rest * fade * fade * (3 - 2 * fade), fade))

    def move(x, y):
        col, total, amount = x * edges.W - .5, 0, 0
        for line, rest, fade in left:
            mid, d, f = (np.interp(col, np.arange(edges.W), v) for v in (line, rest, fade))
            near = np.exp(-((y * edges.H - .5 - mid) / 60) ** 2) * f
            total, amount = total + near * d, amount + near
        t = terms(x, y + total / np.maximum(amount, 1) / edges.H, degree)
        return x + t @ c[0, :used], y + total / np.maximum(amount, 1) / edges.H + t @ c[1, :used]
    off, alike = points.miss([still(g) for g in goal], [lambda x, y, m=m: sample(m, *move(x, y)) for m in mine], 6, 6, True)
    for k, line in enumerate(("grey curve", "ribbon", "light fold")):
        d = abs(off[(points.line == k) & (alike > .5)]) * W / edges.W
        print(f"{name}: {line} within {np.percentile(d, 95):.1f} pixels at 95 % of the places, {np.median(d):.1f} at half of them "
              f"({len(d)} of {(points.line == k).sum()} seen)")
    return move


def main():
    if len(sys.argv) != 6:
        sys.exit("usage: fit-frames.py EMERALD MORNING DAY EVENING OUTDIR")
    out = pathlib.Path(sys.argv[5])
    x, y = grid(W, H)
    points = emerald = None
    for name, path in zip(("Emerald", "Morning", "Day", "Evening"), sys.argv[1:5]):
        big = read(out / f"{name}-x4.png")
        ready = true_colours(read(path), big)
        fx, fy = x, y
        if emerald is None:
            emerald = big
        else:
            fx, fy = rows(fit(name, big, emerald, points), x, y)
        px, py = (edges.LEFT + fx * edges.SIZE) * 1672, (edges.TOP + fy * edges.SIZE) * 941
        spare = min(px.min(), 1672 - px.max(), py.min(), 941 - py.max())
        size = np.gradient(px[::16, ::16], axis=1) * np.gradient(py[::16, ::16], axis=0) - np.gradient(px[::16, ::16], axis=0) * np.gradient(py[::16, ::16], axis=1)
        size *= (W / 1672 / edges.SIZE / 16) ** 2
        print(f"{name}: {spare:.1f} pixels of the original left over at the border, stretched {size.min():.2f} to {size.max():.2f}", flush=True)
        if spare < 0:
            sys.exit(f"fit-frames: {name} does not fill the frame, cut more off (make-edges.py)")
        img = sample(ready, fx, fy, cv2.INTER_LANCZOS4)
        cv2.imwrite(str(out / f"{name}-fitted.png"), np.clip(img * 257 + .5, 0, 65535).astype(np.uint16))
        if points is None:
            points = Points(edges.lines(Image.open(out / "Emerald-fitted.png")))


def rows(move, x, y):
    """move() for the whole frame, some rows at a time: every term of the polynomial at once would need gigabytes."""
    parts = [move(x[k:k + 180], y[k:k + 180]) for k in range(0, len(x), 180)]
    return (np.concatenate([p[i] for p in parts]).astype(np.float32) for i in (0, 1))


if __name__ == "__main__":
    main()
