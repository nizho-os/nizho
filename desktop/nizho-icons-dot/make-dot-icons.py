#!/usr/bin/env python3
"""Makes the Nizho Dot icon themes: a rounded tile with one monochrome pixel glyph, in a light and a dark theme.
The 24x24 pixel glyph sits on the 64 tile at exactly 2x (48), so one glyph pixel is a whole number of tile units;
it is sharpest at sizes that are a multiple of 32.
Usage: make-dot-icons.py <glyph dir> <icons.tsv> <out dir>. Standard library only."""
import pathlib
import re
import sys

LOOKS = {
    "Nizho-Dot": dict(tile="#F4F4F2", stroke="#000", glyph="#141414", name="Nizho Dot", inherits="Nizho-Light"),
    "Nizho-Dot-Dark": dict(tile="#1B1B1B", stroke="#fff", glyph="#EDEDEB", name="Nizho Dot Dark", inherits="Nizho"),
}

INDEX = """[Icon Theme]
Name={name}
Comment=Monochrome tiles for Nizho's apps and some KDE apps; other icons come from the Nizho theme
Inherits={inherits}
Directories=scalable/apps,scalable/places

[scalable/apps]
Context=Applications
Size=48
MinSize=8
MaxSize=512
Type=Scalable

[scalable/places]
Context=Places
Size=48
MinSize=32
MaxSize=512
Type=Scalable
"""


def glyph_body(path):
    text = pathlib.Path(path).read_text()
    m = re.search(r"<svg[^>]*>(.*)</svg>", text, re.S)
    if not m:
        raise SystemExit(f"{path}: not an svg")
    return m.group(1).strip()


def tile(body, look):
    body = body.replace('fill="currentColor"', "")
    return (
        '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64" width="64" height="64">'
        f'<rect x="4" y="4" width="56" height="56" rx="15" fill="{look["tile"]}"/>'
        f'<rect x="4.5" y="4.5" width="55" height="55" rx="14.5" fill="none" stroke="{look["stroke"]}" stroke-opacity=".12"/>'
        f'<g transform="translate(8 8) scale(2)" shape-rendering="crispEdges" fill="{look["glyph"]}">{body}</g></svg>\n'
    )


def main(glyphs, tsv, out):
    glyphs, out = pathlib.Path(glyphs), pathlib.Path(out)
    rows = []
    for line in pathlib.Path(tsv).read_text().splitlines():
        if line.strip() and not line.startswith("#"):
            glyph, names = line.split("\t")
            rows.append((glyph, names.split()))
    for theme, look in LOOKS.items():
        root = out / theme
        for sub in ("apps", "places"):
            (root / "scalable" / sub).mkdir(parents=True, exist_ok=True)
        (root / "index.theme").write_text(INDEX.format(**look))
        for glyph, names in rows:
            svg = tile(glyph_body(glyphs / f"{glyph}.svg"), look)
            for name in names:
                sub = "places" if name.startswith("user-trash") else "apps"
                (root / "scalable" / sub / f"{name}.svg").write_text(svg)


if __name__ == "__main__":
    if len(sys.argv) != 4:
        raise SystemExit(__doc__)
    main(*sys.argv[1:])
