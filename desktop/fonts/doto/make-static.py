#!/usr/bin/env python3
"""make-static.py IN.ttf OUT.ttf: the heavy, round-dot Doto that the Dot style's clock uses.

Pins the variable Doto font to wght=900 and ROND=100 and renames it "Nizho Dot", because Qt ignores weight and
style names for a variable font and its default instance has square dots. Needs fontTools. The result is a
modified version of Doto under the SIL Open Font License 1.1 (see OFL.txt and NOTICE.md).
"""
import sys

from fontTools.ttLib import TTFont
from fontTools.varLib.instancer import instantiateVariableFont

NAMES = {1: "Nizho Dot", 2: "Regular", 4: "Nizho Dot Regular", 6: "NizhoDot-Regular", 16: "Nizho Dot", 17: "Regular"}


def main(argv):
    if len(argv) != 3:
        print(__doc__, file=sys.stderr)
        return 2
    font = TTFont(argv[1])
    font = instantiateVariableFont(font, {"wght": 900, "ROND": 100})
    name = font["name"]
    for name_id in (21, 22, 25):
        name.removeNames(nameID=name_id)
    for name_id, value in NAMES.items():
        name.removeNames(nameID=name_id)
        name.setName(value, name_id, 3, 1, 0x409)
        name.setName(value, name_id, 1, 0, 0)
    os2 = font["OS/2"]
    os2.usWeightClass = 400
    os2.fsSelection = (os2.fsSelection & ~0x21) | 0x40  # regular, not bold
    font["head"].macStyle = 0
    font.save(argv[2])
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
