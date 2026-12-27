#!/usr/bin/env python3
"""make-style.py: the four pictures on Settings > Appearance > Style, 440 x 192 (twice their size on screen).

Nizho is its own wallpaper with the shapes of the top bar and the dock; Dot is the dot grid with a dot-matrix clock,
as on the approved still (style.rs draws the mark, whose colour can be chosen). Run it from anywhere after changing a wallpaper or the Dot colours. Needs only Pillow.
"""
import pathlib

from PIL import Image, ImageDraw, ImageFont

HERE = pathlib.Path(__file__).resolve().parent
DESKTOP = HERE.parents[2] / "desktop"
SIZE = (440, 192)
BAR = 16
DOCK = (150, 164, 290, 182)
SS = 4


def shape(draw_on):
    """A mask drawn four times larger, for round corners."""
    mask = Image.new("L", (SIZE[0] * SS, SIZE[1] * SS), 0)
    draw_on(ImageDraw.Draw(mask))
    return mask.resize(SIZE, Image.BOX)


def scaled(box):
    return tuple(v * SS for v in box)


def nizho(dark):
    art = Image.open(DESKTOP / "wallpapers" / ("ribbon-dark.png" if dark else "ribbon-light.png")).convert("RGB")
    h = round(art.width * SIZE[1] / SIZE[0])
    top = round((art.height - h) * 0.72)
    im = art.crop((0, top, art.width, top + h)).resize(SIZE, Image.LANCZOS)
    tint = Image.new("RGB", SIZE, (20, 24, 28) if dark else (255, 255, 255))
    alpha = shape(lambda d: (d.rectangle(scaled((0, 0, SIZE[0], BAR)), fill=200),
                             d.rounded_rectangle(scaled(DOCK), 9 * SS, fill=200)))
    return Image.composite(tint, im, alpha)


def dot(dark):
    bg, ink, grid, line = (((10, 10, 10), (242, 242, 240), 26, 60) if dark else ((238, 238, 236), (17, 17, 17), 34, 56))
    im = Image.new("RGB", SIZE, bg)

    def paint(colour, alpha):
        im.paste(Image.composite(Image.new("RGB", SIZE, colour), im, alpha))

    full = Image.new("RGB", SIZE, ink)
    dots = shape(lambda d: [d.ellipse(scaled((x - 1.5, y - 1.5, x + 1.5, y + 1.5)), fill=grid * 3 // 2)
                            for y in range(BAR + 10, SIZE[1], 12) for x in range(8, SIZE[0], 12)])
    im = Image.composite(full, im, dots)
    d = ImageDraw.Draw(im)
    edge = tuple(round(b + (i - b) * line / 255) for b, i in zip(bg, ink))
    d.rectangle((0, 0, SIZE[0], BAR - 1), fill=bg)
    d.rectangle((0, BAR, SIZE[0], BAR + 1), fill=edge)
    ring = shape(lambda m: (m.rounded_rectangle(scaled(DOCK), 9 * SS, fill=255),
                            m.rounded_rectangle(scaled((DOCK[0] + 2, DOCK[1] + 2, DOCK[2] - 2, DOCK[3] - 2)), 7 * SS, fill=0)))
    inside = shape(lambda m: m.rounded_rectangle(scaled(DOCK), 9 * SS, fill=255))
    im = Image.composite(Image.new("RGB", SIZE, bg), im, inside)
    im = Image.composite(Image.new("RGB", SIZE, edge), im, ring)
    font = ImageFont.truetype(str(DESKTOP / "fonts" / "doto" / "NizhoDot.ttf"), 60)
    ImageDraw.Draw(im).text((28, 58), "14:52", font=font, fill=ink)
    return im


if __name__ == "__main__":
    for name, make in (("nizho", nizho), ("dot", dot)):
        for dark in (False, True):
            make(dark).save(HERE / f"style-{name}-{'dark' if dark else 'light'}.png", optimize=True)
