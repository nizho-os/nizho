#!/usr/bin/env python3
"""Draw the Nizho start menu (GRUB theme "The ribbon runs to your choice"), once per screen size.

    python3 make-theme.py SRC RIBBON OUT

SRC holds logo-src.png and icons/, RIBBON is desktop/wallpapers/ribbon-dark.png. OUT receives the folders
720, 1080 and 1440: nizho-grub-theme copies the one that fits the screen to /boot. Needs Pillow, NumPy,
rsvg-convert, grub2-mkfont and the variable Inter font.

Numbers are in units of a 1280x720 screen (u); each set is drawn at its own size, never enlarged.

A line is three layers, and GRUB draws them in this order:
  1. a box: on_* for the chosen line (the ribbon, and a white plate behind the words), off_* for the others
     (empty, see below);
  2. the line's picture, icons/CLASS.png: icon, name and explanation in Inter. The letters are partly
     see-through, so they are dim on black and light up on the white plate;
  3. the entry's title in GRUB's own letters, the small technical name to the right of the words: light on
     the chosen line, dim on the others.

An entry without a picture (no class yet, because ostree has just written the file again, or a picture that
is missing or damaged) must stay readable at any moment, without a program having to run first. Its title
does that: it is drawn on every line, on black, in a colour that can be read there. So nothing may be put
under the titles, and item_color must never be black again. One case is left: the chosen line without its
picture shows the bare white plate, and on a screen wider than the set's narrowest the plate reaches under
the light title. The lines above and below stay readable, and nizho-grub-theme writes a damaged picture again.

off_* stays although it is empty: GRUB takes the place of a line's picture and title from the larger edge of
both boxes, and 12_nizho_menu.cfg in each computer's grub.cfg looks for these files.
"""
import io
import os
import shutil
import subprocess
import sys

import numpy as np
from PIL import Image, ImageDraw, ImageFont

FOOT = 0.74      # GRUB clears its window when a system starts: it ends here, and the ribbon below it stays
MARGIN = 88      # left margin, and the fixed left piece of the boxes
ITEM, PITCH, ABOVE, BELOW = 40, 90, 20, 44      # a line's box; from line to line; what the ribbon needs above and below it
WORDS, NAME, SAY = 58, (29, 560), (15, 430)     # name and explanation: from the margin, Inter size and weight
MID = 46         # the middle of the name in a line's picture, which is 92 high
# Per set: pixels a unit, and the narrowest and widest screen it is used for (nizho-grub-theme picks). GRUB
# stretches the boxes to the screen's width and not the pictures, so the pictures must cover the white plate
# at both ends.
SETS = {"720": (1, 1024, 1720), "1080": (1.5, 1580, 2700), "1440": (2, 2150, 3860)}
# Where the title starts, and its colour on the lines not chosen: as in the approved picture
# (835 of 1920 pixels; 7.0:1 on black).
TITLE, DIM = 556, "#8C9993"
LINES = {"nizho": ("Nizho", "The current version"),
         "nizho-previous": ("Previous version", "If an update goes wrong. Your files stay."),
         "nizho-newer": ("Newer version", "Not in use now. Your files stay."),
         "nizho-other": ("Another version", "Also on this computer. Your files stay."),
         "nizho-basic": ("Basic graphics", "If the screen stays black"),
         "windows": ("Windows", "Also on this computer"),
         "efi": ("Firmware settings", "The computer's own settings (BIOS)"),
         "os": ("Another system", "Also on this computer")}
# One theme file per number of lines: fewer lines start this much lower. 12_nizho_menu.cfg counts and picks.
DOWN = {2: 116, 3: 78, 4: 37, 5: 0}
ICONS = {"nizho-previous": "clock-counter-clockwise", "nizho-newer": "clock-clockwise", "nizho-other": "clock",
         "nizho-basic": "monitor",
         "windows": "windows-logo-fill", "efi": "cpu", "os": "hard-drives"}
# The bright front edge of the ribbon in ribbon-dark.png at 1920x1080.
FRONT = [(0, 787), (100, 777), (200, 760), (300, 740), (400, 713), (500, 680), (600, 642), (700, 600), (800, 558), (900, 521),
         (1000, 491), (1100, 465), (1200, 450), (1300, 444), (1400, 452), (1500, 470), (1628, 510), (1920, 640)]


def smooth(a, b, x):
    t = np.clip((x - a) / (b - a), 0, 1)
    return t * t * (3 - 2 * t)


def rgb(h):
    return tuple(int(h[i:i + 2], 16) for i in (1, 3, 5))


def inter():
    """The variable Inter file, from fontconfig: the names need weight 560. No Inter stops the build."""
    out = subprocess.run(["fc-list", "Inter Variable", "file"], capture_output=True, text=True, check=True).stdout
    files = [line.rstrip().rstrip(":") for line in out.splitlines()]
    files = sorted(f for f in files if "Italic" not in f)
    if not files:
        sys.exit("make-theme: the variable Inter font was not found")
    return files[0]


# ---- the ribbon at the chosen line, as numbers (u, measured from the middle of the name) ----
TURN = 640.0     # where it turns over


def ribbon(x):
    """The bright edge and the other edge at x."""
    mid = 44 + 3.5 * np.exp(-((x - 860) / 130) ** 2) - 24 * smooth(860, 1290, x) + 1.6 * np.sin(x / 1280 * np.pi * 2.2)
    half = np.where(x < TURN, -4.2 * np.clip((TURN - x) / TURN, 0, 1) ** .55 * (1 - .25 * smooth(420, 0, x)),
                    21 * (smooth(TURN - 60, 1130, x) - smooth(TURN - 60, 1130, TURN)) * (1 - .42 * smooth(1080, 1330, x)))
    return mid - half, mid + half


def ribbon_top(row):
    """How far right (u from the margin) the ribbon stays below `row`."""
    x = np.arange(MARGIN, 1280, .5)
    up = np.minimum(*ribbon(x)) - 1
    hit = np.nonzero(up < row)[0]
    return (x[hit[0]] if len(hit) else 1280) - MARGIN


def title_size(k):
    return round(14.8 * k)


def theme_text(k, lines, clock, picture):
    """The theme file for a number of lines; clock and picture are the widths of those pictures in pixels."""
    def p(v):
        return int(round(v * k))
    down = DOWN[lines]
    return THEME.format(foot=round(FOOT * 100), left=p(MARGIN), keys=p(38 + down), clock_top=p(34 + down), clock=clock,
                        clock_left=p(MARGIN) + clock, clock_height=p(32), top=p(68 + down), icon=picture, icon_height=p(2 * MID),
                        space=p(TITLE - MARGIN) - picture, dim=DIM, item=p(ITEM), spacing=p(PITCH) - p(ITEM), font=title_size(k), bar=p(6))


class Set:
    def __init__(self, src, out, name, font, art):
        self.src, self.out, self.font_file, self.art = src, out, font, art
        self.k, lo, hi = SETS[name]
        stretch = [(w - self.px(MARGIN)) / (self.k * (1280 - MARGIN)) for w in (lo, hi)]
        self.least, self.most = stretch
        os.makedirs(f"{out}/icons", exist_ok=True)

    def px(self, v):
        return int(round(v * self.k))

    def save(self, im, name):
        # RGBA everywhere: GRUB shows a palette or grey PNG black with coloured fringes.
        if not isinstance(im, Image.Image):
            im = Image.fromarray(np.clip(im + .5, 0, 255).astype("uint8"))
        im.convert("RGBA").save(f"{self.out}/{name}.png", optimize=True)

    def font(self, size, weight):
        f = ImageFont.truetype(self.font_file, int(round(size * self.k * 4)))
        f.set_variation_by_axes([max(14, min(32, size * self.k)), weight])
        return f

    def text(self, im, x, y, t, size, weight, colour):
        """Drawn four times larger and averaged: smooth edges, whole-pixel baseline."""
        f = self.font(size, weight)
        m = Image.new("L", (im.width * 4, im.height * 4))
        ImageDraw.Draw(m).text((self.px(x) * 4, self.px(y) * 4), t, 255, f, anchor="ls")
        layer = Image.new("RGBA", im.size, rgb(colour) + (0,))
        layer.putalpha(m.resize(im.size, Image.BOX))
        im.alpha_composite(layer)

    def nine(self, im, name, left, top, bottom):
        """Cut a box into GRUB's pieces: fixed left, top and bottom, a middle that is stretched, no right piece."""
        w, h = im.size
        for y, y0, y1 in (("n", 0, top), ("", top, h - bottom), ("s", h - bottom, h)):
            for x, x0, x1 in (("w", 0, left), ("", left, w)):
                if y1 > y0:
                    self.save(im.crop((x0, y0, x1, y1)), f"{name}_{(y + x) or 'c'}")

    # ---- the parts ----
    def background(self):
        """The night Ribbon squeezed to a third and resting on the foot, black above FOOT."""
        w, h = round(1280 * self.k), round(720 * self.k)
        low, top = round(h * .32), round(h * FOOT)
        art, n = self.art, h - top
        a = np.asarray(Image.fromarray(art.astype("uint8")).resize((w, low), Image.LANCZOS), float)
        out = np.zeros((h, w, 3))
        out[top:] = a[low - n:] * smooth(0, .5, np.arange(n) / n)[:, None, None]
        # The bright edge is thinner than a pixel after the squeeze: drawn again in its own colour.
        xs = np.arange(w) + .5
        at = np.interp(xs * 1920 / w, np.arange(1920), edge(art))
        y = h - (1074 - at) * low / 1074
        colour = np.array([art[int(at[i]) - 5:int(at[i]) + 4, min(int(x * 1920 / w), 1919)].max(0) for i, x in enumerate(xs)])
        cover = np.clip(1.15 - abs(np.arange(h)[:, None] + .5 - y), 0, 1) * smooth(1390, 1290, xs * 1920 / w) * .85
        self.save(out * (1 - cover[..., None]) + colour[None] * cover[..., None], "background")

    def header(self):
        """The key help, and the countdown: words and five marks are one bar picture, so they go when a key stops it."""
        im = Image.new("RGBA", (self.px(360), self.px(24)))
        self.text(im, 0, 17, "Arrow keys to choose, Enter to start", 14.5, 450, "#94A39C")
        self.save(im, "keys")
        words, cell = 184, 26
        im = Image.new("RGBA", (self.px(words + cell * 5), self.px(32)))
        self.text(im, 0, 21, "The chosen line starts in", 14.5, 450, "#94A39C")
        d = ImageDraw.Draw(im)
        for i in range(5):
            x = self.px(words) + self.px(cell) * i
            d.rectangle((x + self.px(6), self.px(15), x + self.px(cell) - 1, self.px(15) + self.px(3) - 1), rgb("#4DB491") + (255,))
        self.clock = im.width
        self.nine(im, "clock", self.px(words), 0, 0)
        self.save(Image.new("RGBA", (8, self.px(32)), (0, 0, 0, 255)), "gone_c")
        self.save(Image.new("RGBA", (4, 4), rgb("#4DB491") + (255,)), "thumb_c")
        self.save(Image.new("RGBA", (4, 4), rgb("#94A39C") + (70,)), "track_c")

    def plates(self):
        """Where the white plate of the chosen line lies, and what covers it, in pixels of a line."""
        k = self.k
        self.words = max(WORDS + self.font(*style).getlength(t) / 4 / k for line in LINES.values() for t, style in zip(line, (NAME, SAY))) + 1
        self.white = (self.px(1), self.px(self.words / self.least))                     # from the margin, before stretching
        self.cover = int(np.ceil(self.white[1] * self.most)) + 1                        # the pictures' width
        self.cover_rows = (self.px(-23), int(34.5 * k))                                 # from the middle of the name

    def boxes(self):
        """on_*: one satin band of the logo's ribbon. It lies thin under the chosen name, turns over once and opens
        towards the right: two clear edges and a body between them, no halo. Colours are measured from the logo and
        the night wallpaper."""
        q, w, h = 4, self.px(1280), self.px(ABOVE) + self.px(ITEM) + self.px(BELOW)      # drawn q times larger, then averaged
        name = self.px(ABOVE) + self.px(ITEM) / 2
        x = (np.arange(w * q) + .5) / q / self.k
        y = ((np.arange(h * q) + .5) / q - name) / self.k
        lit, far = ribbon(x)
        up, low = np.minimum(lit, far), np.maximum(lit, far)
        across = np.clip((y[:, None] - lit[None]) / np.where(abs(far - lit) < .01, .01, far - lit)[None], 0, 1)
        front = [(0, (92, 226, 164)), (.10, (38, 203, 134)), (.36, (18, 140, 92)), (.72, (8, 84, 56)), (1, (5, 56, 38))]
        back = [(0, (44, 186, 128)), (1, (12, 98, 66))]
        turned = smooth(TURN - 30, TURN + 90, x)[None]
        c = np.empty((h * q, w * q, 3))
        for i in range(3):
            c[..., i] = (np.interp(across, *zip(*[(p, col[i]) for p, col in front])) * turned
                         + np.interp(across, *zip(*[(p, col[i]) for p, col in back])) * (1 - turned))
        c *= np.where(x > TURN, .62 + .38 * np.exp(-((x - 1010) / 210) ** 2), .80 + .20 * smooth(0, TURN * .4, x))[None, :, None]
        a = ((y[:, None] >= up[None]) & (y[:, None] <= low[None])).astype(float)
        # a fine lit thread along the bright edge
        thread = np.clip((.55 + .35 * smooth(TURN, 1000, x) - abs(y[:, None] - lit[None])) * q * self.k + .5, 0, 1)
        t = np.exp(-((x - 1010) / 300) ** 2)[None, :, None]
        c = c * (1 - thread[..., None]) + (np.array([96, 214, 160.]) * (1 - t) + np.array([178, 242, 214.]) * t) * thread[..., None]
        a = np.maximum(a, thread)

        def average(z):
            return z.reshape(h, q, w, q, -1).mean((1, 3))
        alpha = average(a)
        colour = average(c * a[..., None]) / np.maximum(alpha, 1e-6)
        on = Image.fromarray(np.clip(np.dstack([colour, alpha * 255]) + .5, 0, 255).astype("uint8"), "RGBA")
        left, mid = self.px(MARGIN), int(name)
        ImageDraw.Draw(on).rectangle((left + self.white[0], mid + self.px(-22), left + self.white[1], mid + self.px(34) - 1), (255, 255, 255, 255))
        off = Image.new("RGBA", on.size)
        for im, name in ((on, "on"), (off, "off")):
            self.nine(im, name, left, self.px(ABOVE), self.px(BELOW))

    def pictures(self):
        size = (self.cover, self.px(2 * MID))
        for cls, (name, say) in LINES.items():
            layers = []
            for part, keep in (("icon", .60), ("name", .60), ("say", .72)):       # how solid: the rest is the light behind it
                im = Image.new("RGBA", size)
                if part == "icon" and cls in ICONS:
                    n = self.px(34)
                    svg = subprocess.run(["rsvg-convert", "-w", str(n), "-h", str(n), f"{self.src}/icons/{ICONS[cls]}.svg"], capture_output=True, check=True).stdout
                    drawn = Image.new("RGBA", (n, n), rgb("#E6EDE9") + (0,))
                    drawn.putalpha(Image.open(io.BytesIO(svg)).convert("RGBA").getchannel("A"))
                    im.alpha_composite(drawn, (0, self.px(MID - 17)))
                elif part == "name":
                    self.text(im, WORDS, MID + 10.5, name, *NAME, "#F2F6F4")
                elif part == "say":
                    self.text(im, WORDS, MID + 31, say, *SAY, "#BAC7C0")
                layers.append((np.asarray(im, float), keep))
            alpha, colour = np.zeros(size[::-1]), np.zeros((*size[::-1], 3))
            y0, y1 = self.cover_rows                                               # solid black over the white plate
            alpha[self.px(MID) + y0:self.px(MID) + y1] = 255
            for layer, keep in layers:
                a = layer[..., 3] / 255
                colour = colour * (1 - a[..., None]) + layer[..., :3] * keep * a[..., None]
                alpha = alpha * (1 - a) + 255 * keep * a
            im = Image.fromarray(np.clip(np.dstack([colour * 255 / np.maximum(alpha, 1)[..., None], alpha]) + .5, 0, 255).astype("uint8"), "RGBA")
            if cls == "nizho":
                logo = Image.open(f"{self.src}/logo-src.png").convert("RGBA")
                logo = logo.crop(logo.getbbox())
                n = self.px(34)
                logo = logo.resize((n, round(n * logo.height / logo.width)), Image.LANCZOS)
                im.alpha_composite(logo, (0, self.px(MID - 17) + (n - logo.height) // 2))
            self.save(im, f"icons/{cls}")

    def text_files(self):
        f = title_size(self.k)
        for n in DOWN:
            with open(f"{self.out}/theme-{n}.txt", "w") as out:
                out.write(theme_text(self.k, n, self.clock, self.cover))
        # Read only without Secure Boot: with it GRUB refuses font files and uses its own letters.
        mkfont = shutil.which("grub2-mkfont") or shutil.which("grub-mkfont")
        subprocess.run([mkfont, "-n", "NizhoSans", "-s", str(f), "-o", f"{self.out}/sans.pf2", self.font_file], stderr=subprocess.DEVNULL, check=True)

    def check(self):
        """The pictures cover the white plate on every screen this set is used for, never cut the ribbon, and leave
        the titles alone."""
        assert self.white[1] * self.least >= self.px(self.words) - 1, "the white plate is shorter than the words"
        assert self.white[1] * self.most < self.cover <= self.px(ribbon_top(34.5)) * self.least, "the ribbon runs through the words' black"
        assert self.px(self.words) + self.px(8) <= self.px(TITLE - MARGIN), "the words run into the title"
        assert ribbon_top(5.7) == 1280 - MARGIN, "the ribbon runs through the titles"
        assert DIM.upper() != "#000000" and min(rgb(DIM)) >= 0x80, "the title of a line that is not chosen cannot be read on black"
        mid, (y0, y1) = self.px(MID), self.cover_rows
        for cls in LINES:
            a = np.asarray(Image.open(f"{self.out}/icons/{cls}.png"))
            assert a.shape[1] == self.cover and (a[mid + y0:mid + y1, :, 3] > 0).all(), f"{cls}: the white plate shows beside the picture"
            assert (a[mid + y0:mid + y1, self.px(self.words):] == (0, 0, 0, 255)).all(), f"{cls}: the title's place is not solid black"
        for piece in ("nw", "n", "w", "c", "sw", "s"):
            assert not np.asarray(Image.open(f"{self.out}/off_{piece}.png"))[..., 3].any(), "something lies under the titles"


THEME = """# Nizho start menu, written by make-theme.py. How the layers work together is explained there.
title-text: ""
desktop-image: "background.png"
desktop-image-scale-method: "stretch"
desktop-color: "#000000"
# When a system starts, GRUB clears this window and nothing else, then reads the kernel and the initramfs,
# which took 15 s on a Nokia PureBook X14. Every word must be inside it (scripts/test-grub-theme.py).
terminal-left: "0"
terminal-top: "0"
terminal-width: "100%"
terminal-height: "{foot}%"

+ image {{
    left = {left}
    top = {keys}
    file = "keys.png"
}}

+ progress_bar {{
    id = "__timeout__"
    left = 100%-{clock_left}
    top = {clock_top}
    width = {clock}
    height = {clock_height}
    show_text = false
    bar_style = "clock_*.png"
    highlight_style = "gone_*.png"
}}

+ boot_menu {{
    left = 0
    top = {top}
    width = 100%
    height = {foot}%-{top}
    icon_width = {icon}
    icon_height = {icon_height}
    item_icon_space = {space}
    item_height = {item}
    item_spacing = {spacing}
    item_color = "{dim}"
    selected_item_color = "#F2F6F4"
    item_pixmap_style = "off_*.png"
    selected_item_pixmap_style = "on_*.png"
    item_font = "NizhoSans Regular {font}"
    selected_item_font = "NizhoSans Regular {font}"
    item_padding = 0
    scrollbar = true
    scrollbar_width = {bar}
    scrollbar_left_pad = 0
    scrollbar_right_pad = 0
    scrollbar_thumb = "thumb_*.png"
    scrollbar_frame = "track_*.png"
}}
"""


def edge(art):
    """The ribbon's front edge, measured: the brightest step near the known curve."""
    light, x = art.max(-1), np.arange(1920)
    guess = np.interp(x, *zip(*FRONT))
    y = guess.copy()
    for i in range(1480):
        lo = int(guess[i]) - 26
        y[i] = lo + int(np.argmax(light[lo:lo + 60, i] - light[lo + 3:lo + 63, i])) + 1
    y[:1480] = [np.median(y[max(0, i - 25):i + 26]) for i in range(1480)]
    k = np.hanning(41)
    return np.convolve(np.pad(y, 20, "edge"), k / k.sum(), "valid")


def main(src, ribbon_file, out):
    art = np.asarray(Image.open(ribbon_file).convert("RGB").resize((1920, 1080), Image.LANCZOS), float)[:1074]
    font = inter()
    for name in SETS:
        s = Set(src, f"{out}/{name}", name, font, art)
        for step in (s.background, s.header, s.plates, s.boxes, s.pictures, s.text_files, s.check):
            step()
        print(f"make-theme: wrote {out}/{name}")


if __name__ == "__main__":
    main(*sys.argv[1:])
