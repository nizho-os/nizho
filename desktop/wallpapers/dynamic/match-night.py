#!/usr/bin/env python3
# match-night.py EMERALD.png EMERALD-x4.png SUNRISE.png MORNING.png DAY.png EVENING.png OUTDIR
#
# The wallpaper of the dark look (Emerald Waves, a night picture, 1672x941, and the same enlarged 4x) is its own
# artwork: its lower ribbon and grey curve run a little beside those of the daytime ribbon, and the opening after a
# start knows only Day's lines (../reveal/make-edges.py). This bends the whole night picture gently until those two edges lie on the Day picture's, and shifts
# Sunrise, Morning and Evening the same careful way. Each move is one low-order polynomial over the whole picture,
# never a local tug, so the drawn curves stay smooth. Colours are not touched. Writes Emerald, Sunrise, Morning and
# Evening (3840x2160) to OUTDIR. Needs opencv-python and numpy.
import sys

import cv2
import numpy as np

W, H, w0, h0 = 3840, 2160, 1672, 941
Poly = np.polynomial.Polynomial


def read(path):
    img = cv2.imread(path)
    if img is None:
        sys.exit(f"match-night: cannot read {path}")
    return img


def trace(img, guess, win):
    """An edge near a guessed path: the strongest vertical step in each column, as a smooth curve y(x)."""
    g = cv2.GaussianBlur(cv2.cvtColor(img, cv2.COLOR_BGR2GRAY).astype(np.float32), (0, 0), 1.5)
    d = np.abs(cv2.Sobel(g, cv2.CV_32F, 0, 1, ksize=3))
    gx, gy = zip(*guess)
    xs = np.arange(int(gx[0]), int(gx[-1]) + 1, 8)
    ys = []
    for x in xs:
        y = np.interp(x, gx, gy)
        a, b = max(0, int(y - win)), min(h0, int(y + win))
        ys.append(a + int((d[a:b, x] * np.exp(-((np.arange(a, b) - y) / win) ** 2)).argmax()))
    p, ys = Poly.fit(xs, ys, 7), np.array(ys, float)
    ok = abs(p(xs) - ys) < 4
    return Poly.fit(xs[ok], ys[ok], 7)


def night_map(night, day):
    """Where each point of the Day layout comes from in the night picture (both in 1672x941 pixels)."""
    k = w0 / 700
    e1 = trace(night, [(0, 674), (200, 648), (400, 590), (600, 515), (800, 432), (1050, 395), (1275, 442)], 30)
    e2 = trace(night, [(650, 940), (800, 740), (950, 600), (1100, 515), (1275, 442), (1450, 415), (1671, 410)], 45)
    d1 = trace(day, [(x * k, y * k) for x, y in ((0, 287), (60, 281), (150, 262), (300, 208), (400, 173), (465, 162), (530, 166), (595, 185))], 35)
    d2 = trace(day, [(x * k, y * k) for x, y in ((268, 394), (330, 333), (400, 272), (500, 216), (595, 185), (699, 171))], 45)

    def at(f, lo, hi):                                        # x where f is smallest
        x = np.linspace(lo, hi, 4000)
        return x[np.argmin(f(x))]
    # three landmarks: where the grey curve leaves the bottom, the ribbon's crest, where the two edges meet
    me, md = at(lambda x: abs(e1(x) - e2(x)), 1200, 1330), at(lambda x: abs(d1(x) - d2(x)), 1350, 1480)
    ce, cd = at(e1, 950, 1150), at(d1, 1000, 1250)
    be, bd = at(lambda x: abs(e2(x) - 938), 640, 760), at(lambda x: abs(d2(x) - 938), 600, 760)
    q1, q2 = np.polyfit([0, cd, md], [4, ce, me], 2), np.polyfit([bd, md], [be, me], 1)
    x1, x2, bx = np.linspace(0, md * .985, 40), np.linspace(bd, w0 - 1, 40), np.linspace(0, w0 - 1, 9)
    s1, s2, sb = np.polyval(q1, x1), np.polyval(q2, x2), np.clip(np.polyval(q1, bx), 4, 1500)
    to = np.vstack([np.c_[x1, d1(x1)], np.c_[x2, d2(x2)], np.c_[bx, 0 * bx], [[0, 300], [0, 940], [300, 940]]])
    fro = np.vstack([np.c_[s1, e1(s1)], np.c_[s2, e2(np.clip(s2, be, w0 - 1))], np.c_[sb, 0 * bx + 4],
                     [[4, 300], [4, 936], [303, 936]]])

    def terms(x, y, deg=5):
        u, v = np.asarray(x, float) / w0, np.asarray(y, float) / h0
        return [u ** i * v ** j for i in range(deg + 1) for j in range(deg + 1 - i)]
    weight = np.r_[np.full(80, 4.), np.full(len(to) - 80, .6)][:, None]
    # a plain linear map first, then a damped fifth-order correction, so nothing swings between the edges
    flat = np.stack([np.ones(len(to)), to[:, 0] / w0, to[:, 1] / h0], 1)
    c0 = np.linalg.lstsq(flat * weight, fro * weight, rcond=None)[0]
    a = np.stack(terms(to[:, 0], to[:, 1]), 1) * weight
    c = np.linalg.solve(a.T @ a + .02 * np.eye(a.shape[1]), a.T @ ((fro - flat @ c0) * weight))

    def source(x, y):
        t = terms(x, y)
        return [c0[0, k] + c0[1, k] * x / w0 + c0[2, k] * y / h0 + sum(c[i, k] * t[i] for i in range(len(t))) for k in (0, 1)]
    return source, d1, d2


def fine_edge(img, near, lo, hi):
    """The same edge at full size, within 36 pixels of a known path."""
    xs, ys = np.arange(lo, hi, 40), []
    for x in xs:
        y = int(round((near(x * w0 / W) + .5) * H / h0))
        top = max(0, y - 36)
        part = cv2.cvtColor(img[top:y + 37, max(0, x - 3):x + 4], cv2.COLOR_BGR2GRAY).astype(np.float32)
        ys.append(top + int(abs(np.gradient(cv2.GaussianBlur(part, (0, 0), 1.6).mean(1))).argmax()))
    p, ys = Poly.fit(xs, ys, 9), np.array(ys, float)
    ok = abs(p(xs) - ys) < 5
    return Poly.fit(xs[ok], ys[ok], 9)


def match_night(small, big, day):
    source, d1, d2 = night_map(small, cv2.resize(day, (w0, h0), interpolation=cv2.INTER_AREA))
    x, y = np.meshgrid(np.arange(W, dtype=np.float32), np.arange(H, dtype=np.float32))
    mx, my = source((x + .5) * w0 / W - .5, (y + .5) * h0 / H - .5)
    k = big.shape[1] / w0
    mx, my = (((m + .5) * k - .5).astype(np.float32) for m in (mx, my))
    lower, curve = (20, 3170), (1500, 3820)                   # where each edge is clear in both pictures
    day_a, day_b = fine_edge(day, d1, *lower), fine_edge(day, d2, *curve)
    cols = np.arange(W)
    ca, cb = np.clip(cols, *lower), np.clip(cols, *curve)
    for step in range(3):
        out = cv2.remap(big, mx, my, cv2.INTER_LANCZOS4, borderMode=cv2.BORDER_REFLECT)
        off_a, off_b = fine_edge(out, d1, *lower)(ca) - day_a(ca), fine_edge(out, d2, *curve)(cb) - day_b(cb)
        worst = max(abs(off_a).max(), abs(off_b).max())
        print(f"Night: edges within {worst:.1f} pixels of Day's")
        if step == 2:
            break
        near_a = np.exp(-((y - day_a(ca)) / 260) ** 2) / (1 + np.exp((x - 3300) / 60))
        near_b = np.exp(-((y - day_b(cb)) / 260) ** 2) / (1 + np.exp(-(x - 1350) / 60))
        dy = ((near_a * off_a + near_b * off_b) / np.maximum(near_a + near_b, 1)).astype(np.float32)
        mx, my = (cv2.remap(m, x, y + dy, cv2.INTER_LINEAR, borderMode=cv2.BORDER_REPLICATE) for m in (mx, my))
    if worst > 4:
        sys.exit("match-night: the night picture does not line up")
    return out


def ease(t):
    t = np.clip(t, 0, 1)
    return t * t * (3 - 2 * t)


def hold(x, y):
    """0 at the borders, so nothing is pulled in from outside the picture."""
    return ease(x / .22) * ease((1 - x) / .22), ease(y / .10) * ease((1 - y) / .10)


def cubic(x, y):
    return [x ** a * y ** b for a in range(4) for b in range(4 - a)]


def outlines(img):
    g = cv2.cvtColor(cv2.resize(img, (960, 540), interpolation=cv2.INTER_AREA), cv2.COLOR_BGR2GRAY).astype(np.float32)
    g = np.log1p(cv2.GaussianBlur(g, (0, 0), 1.6))
    m = cv2.magnitude(cv2.Sobel(g, 5, 1, 0), cv2.Sobel(g, 5, 0, 1))
    return cv2.GaussianBlur(np.minimum(m / np.percentile(m, 99), 1).astype(np.float32), (0, 0), 2.2)


def nudge(name, img, day):
    """Shift a daytime picture onto Day: one cubic for the whole picture, fitted on the outlines, coarse to fine."""
    goal, mine = outlines(day), outlines(img)
    y, x = np.mgrid[0:540, 0:960].astype(np.float32)
    hx, hy = hold(x / 960, y / 540)
    t = cubic(x / 480 - 1, y / 270 - 1)
    n = len(t)
    c, damp = np.zeros(2 * n), np.r_[np.full(n, 150.), np.full(n, 60.)]
    for blur in (9, 5, 3, 2):
        a, b = (cv2.GaussianBlur(e, (0, 0), blur) for e in (goal, mine))
        a, b = a / a.std(), b / b.std()
        for _ in range(25):
            dx = (hx * sum(c[i] * t[i] for i in range(n))).astype(np.float32)
            dy = (hy * sum(c[n + i] * t[i] for i in range(n))).astype(np.float32)
            now = cv2.remap(b, x + dx, y + dy, cv2.INTER_LINEAR, borderMode=cv2.BORDER_REPLICATE)
            gx, gy, r = cv2.Sobel(now, 5, 1, 0) / 8, cv2.Sobel(now, 5, 0, 1) / 8, a - now
            k = 1 / (1 + (r / .8) ** 2)
            j = np.stack([(gx * hx * q).ravel() for q in t] + [(gy * hy * q).ravel() for q in t], 1)
            step = np.linalg.solve(j.T @ (j * k.ravel()[:, None]) + np.diag(damp), j.T @ (r * k).ravel() - damp * c * .03)
            c += step
            if abs(step).max() < 2e-3:
                break
    x, y = np.meshgrid(np.arange(W, dtype=np.float32), np.arange(H, dtype=np.float32))
    hx, hy = hold(x / W, y / H)
    t = cubic(x / W * 2 - 1, y / H * 2 - 1)
    dx, dy = (4 * h * sum(c[o + i] * t[i] for i in range(n)) for h, o in ((hx, 0), (hy, n)))
    out = cv2.remap(img, (x + dx).astype(np.float32), (y + dy).astype(np.float32), cv2.INTER_LANCZOS4, borderMode=cv2.BORDER_REFLECT)
    before, after = (float(abs(goal - outlines(i)).mean()) for i in (img, out))
    print(f"{name}: outline difference {before:.4f} -> {after:.4f}, moved up to {max(abs(dx).max(), abs(dy).max()):.0f} pixels")
    if after >= before:
        sys.exit(f"match-night: {name} did not get closer")
    return out


def main():
    if len(sys.argv) != 8:
        sys.exit("usage: match-night.py EMERALD EMERALD-x4 SUNRISE MORNING DAY EVENING OUTDIR")
    small, big, sunrise, morning, day, evening = map(read, sys.argv[1:7])
    out = sys.argv[7]
    cv2.imwrite(f"{out}/Emerald.png", match_night(small, big, day))
    for name, img in (("Sunrise", sunrise), ("Morning", morning), ("Evening", evening)):
        cv2.imwrite(f"{out}/{name}.png", nudge(name, img, day))


if __name__ == "__main__":
    main()
