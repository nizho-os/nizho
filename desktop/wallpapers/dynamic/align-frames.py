#!/usr/bin/env python3
# align-frames.py REF SMALL1 BIG1 [SMALL2 BIG2 ...] OUTDIR
#
# Lines the lit versions of one artwork up with each other, so the dynamic wallpaper's blends do not show
# doubled edges. The daytime Ribbon pictures share one composition, but each is a few pixels off the others.
#
# Each SMALL picture (the original) is matched to REF (the original of the reference frame) with OpenCV's
# ECC on edge maps, as an affine transform. The matching BIG picture (the same original enlarged 4x) is
# then warped with that transform and written to OUTDIR as 3840x2160 PNG, in one resample. All frames
# get the same small zoom, the least that keeps every edge inside every original, so no frame shows a
# border. The reference frame is passed as one of the pairs too; its transform is the identity.
#
# Needs opencv-python and numpy. Prints the transforms and the zoom.
import sys

import cv2
import numpy as np

OW, OH = 3840, 2160


def edges(img):
    g = cv2.GaussianBlur(cv2.cvtColor(img, cv2.COLOR_BGR2GRAY), (0, 0), 2)
    m = cv2.magnitude(cv2.Sobel(g, cv2.CV_32F, 1, 0), cv2.Sobel(g, cv2.CV_32F, 0, 1))
    return cv2.GaussianBlur(m / (m.max() + 1e-6), (0, 0), 3)


def read(path):
    img = cv2.imread(path)
    if img is None:
        sys.exit(f"align-frames: cannot read {path}")
    return img


def main():
    args = sys.argv[1:]
    if len(args) < 4 or len(args) % 2:
        sys.exit("usage: align-frames.py REF SMALL1 BIG1 [SMALL2 BIG2 ...] OUTDIR")
    ref_small, pairs, out = read(args[0]), args[1:-1], args[-1]
    ref = edges(ref_small)
    sh, sw = ref.shape
    frames = []
    for small_path, big_path in zip(pairs[0::2], pairs[1::2]):
        small = read(small_path)
        if small.shape[:2] != (sh, sw):
            sys.exit(f"align-frames: {small_path} is not the size of the reference")
        m = np.eye(2, 3, dtype=np.float32)
        criteria = (cv2.TERM_CRITERIA_EPS | cv2.TERM_CRITERIA_COUNT, 300, 1e-6)
        _, m = cv2.findTransformECC(ref, edges(small), m, cv2.MOTION_AFFINE, criteria, None, 5)
        print(small_path, np.round(m, 4).tolist())
        frames.append((big_path, m.astype(np.float64)))

    big_h, big_w = read(frames[0][0]).shape[:2]
    scale = big_w / sw  # the enlargement (4x)
    kx, ky = big_w / OW, big_h / OH
    cx, cy = big_w / 2, big_h / 2

    def source(x, y, m, zoom):
        # output pixel -> reference (big) coordinates -> this frame's big coordinates
        px = cx + (x - OW / 2) * kx / zoom
        py = cy + (y - OH / 2) * ky / zoom
        a, t = m[:, :2], m[:, 2] * scale
        return a[0, 0] * px + a[0, 1] * py + t[0], a[1, 0] * px + a[1, 1] * py + t[1]

    edge_x = np.array([0, OW, 0, OW, OW / 2, OW / 2, 0, OW], dtype=np.float64)
    edge_y = np.array([0, 0, OH, OH, 0, OH, OH / 2, OH / 2], dtype=np.float64)
    zoom = 1.0
    while True:
        inside = True
        for _, m in frames:
            sx, sy = source(edge_x, edge_y, m, zoom)
            inside &= bool((sx >= 2).all() and (sx <= big_w - 3).all() and (sy >= 2).all() and (sy <= big_h - 3).all())
        if inside:
            break
        zoom += 0.002
        if zoom > 1.2:
            sys.exit("align-frames: the frames are too far apart to line up")
    print(f"zoom {zoom:.3f}")

    gx, gy = np.meshgrid(np.arange(OW, dtype=np.float64), np.arange(OH, dtype=np.float64))
    for i, (big_path, m) in enumerate(frames):
        sx, sy = source(gx, gy, m, zoom)
        img = cv2.remap(read(big_path), sx.astype(np.float32), sy.astype(np.float32), cv2.INTER_LANCZOS4,
                        borderMode=cv2.BORDER_CONSTANT, borderValue=(255, 0, 255))
        if (img == (255, 0, 255)).all(axis=2).any():
            sys.exit(f"align-frames: {big_path} reaches past its border")
        cv2.imwrite(f"{out}/frame{i}.png", img)


if __name__ == "__main__":
    main()
