#!/usr/bin/env python3
"""The top bar menu draws its own ground on the pop-up background of the Nizho Plasma style. Both cut the lower
corners at 45 degrees, and the cuts must be the same: with another shape behind it, the small triangles outside the
menu's cut show that shape in place of the wallpaper."""
import importlib.util
import os
import re
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))


def read(path):
    with open(os.path.join(ROOT, path), encoding="utf-8") as f:
        return f.read()


sys.dont_write_bytecode = True
spec = importlib.util.spec_from_file_location("style", os.path.join(ROOT, "desktop/plasma-style/make-panel-svg.py"))
style = importlib.util.module_from_spec(spec)
spec.loader.exec_module(style)

cut = int(re.search(r"property int cut: (\d+)", read("desktop/plasma-quicksettings/contents/ui/parts/MenuFrame.qml"))[1])
assert style.DIALOG["CORNER"] == "cut", style.DIALOG["CORNER"]
assert style.DIALOG["R"] == cut, (style.DIALOG["R"], cut)

svg = style.svg(style.DIALOG, style.DIALOG["FILL"])
for name in ("bottomleft", "bottomright"):
    piece = re.search(rf'<g id="{name}".*?</g></g>', svg, re.S)[0]
    # Two shapes, the ground and its line, both starting on the cut from corner to corner: nothing outside it.
    assert re.findall(r' d="M 0 (\d+) L (\d+) 0 L', piece) == [(str(cut), str(cut))] * 2, piece
    assert " A " not in piece, piece

# Both looks choose this style, so that no other one is behind the menu.
look = read("system/nizho-apply-look")
for name in ("nizho-light", "nizho-dark"):
    assert name in look, name
print("menu corners: OK")
