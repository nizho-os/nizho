#!/usr/bin/env python3
"""Checks the copies of Accent.qml / accent.js are byte-identical and unit-tests the colour maths.

The JS is tested with node when it is on the host, otherwise with a Python port of the same logic.
"""
import hashlib, json, pathlib, re, shutil, subprocess, sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
DIRS = [
    "desktop/plasma-spaces", "desktop/plasma-launcher", "desktop/plasma-statuspill",
    "desktop/plasma-search", "desktop/plasma-quicksettings", "desktop/nizho-dock/org.nizho.dock",
]
FILES = ["Accent.qml", "accent.js"]
# Crest keeps only the JS, in its look directory (a different layout from the Plasma pieces).
CREST_JS = "desktop/nizho-crest/qml/looks/nizho/accent.js"
fails = []


def check(cond, msg):
    if not cond:
        fails.append(msg)
        print("FAIL", msg)


# 1. copies identical
for f in FILES:
    digests = {}
    for d in DIRS:
        p = ROOT / d / "contents/ui" / f
        check(p.is_file(), f"missing {p}")
        if p.is_file():
            digests[d] = hashlib.sha256(p.read_bytes()).hexdigest()
    check(len(set(digests.values())) == 1, f"{f} copies differ: {digests}")

p = ROOT / CREST_JS
check(p.is_file(), f"missing {p}")
if p.is_file():
    check(p.read_bytes() == (ROOT / DIRS[0] / "contents/ui/accent.js").read_bytes(), "Crest accent.js differs from the Plasma copies")

# The format wheel and the edit window: the same JS, their shades of the accent, and how they read it.
for f in ("accent.js", "shades.js"):
    copies = [ROOT / "convert" / d / f for d in ("wheel", "edit")]
    check(all(c.is_file() for c in copies) and len({c.read_bytes() for c in copies}) == 1, f"{f} of the wheel and the edit window differ")
p = ROOT / "convert/wheel/accent.js"
check(p.is_file() and p.read_bytes() == (ROOT / DIRS[0] / "contents/ui/accent.js").read_bytes(), "the wheel's accent.js differs from the Plasma copies")
readers = [re.search(r"QColor accent\(\) const\n    \{\n.*?\n    \}\n", (ROOT / "convert" / d / "main.cpp").read_text(), re.S) for d in ("wheel", "edit")]
check(all(readers) and len({r.group(0) for r in readers}) == 1, "the wheel and the edit window read the accent differently")

# 1a. Accent.qml must not start processes or poll
for d in DIRS:
    p = ROOT / d / "contents/ui/Accent.qml"
    if p.is_file():
        t = p.read_text()
        for bad in ("kreadconfig6", "P5Support"):
            check(bad not in t, f"{p} contains {bad}")

# 1b. the privacy indicator's shared text, used by the bar pill, quick settings and the Dot privacy tile
CAPTURE_DIRS = ["desktop/plasma-statuspill", "desktop/plasma-quicksettings", "desktop/plasma-dot-privacy"]
cap = {d: (ROOT / d / "contents/ui/Captures.js") for d in CAPTURE_DIRS}
for d, p in cap.items():
    check(p.is_file(), f"missing {p}")
if all(p.is_file() for p in cap.values()):
    check(len({hashlib.sha256(p.read_bytes()).hexdigest() for p in cap.values()}) == 1, "Captures.js copies differ")

# 1c. the thin line of whole pixels, used by the menu and the bar pill
lines = [ROOT / "desktop/plasma-quicksettings/contents/ui/parts/Hairline.qml", ROOT / "desktop/plasma-statuspill/contents/ui/Hairline.qml"]
check(all(p.is_file() for p in lines) and len({p.read_bytes() for p in lines}) == 1, "Hairline.qml copies differ")
plates = [ROOT / d / "contents/ui/Plate.js" for d in ("desktop/plasma-search", "desktop/plasma-statuspill")]
check(all(p.is_file() for p in plates) and len({p.read_bytes() for p in plates}) == 1, "Plate.js copies differ")
for p in plates:
    main = (p.parent / "main.qml").read_text()
    check("Plate.fill(" in main and "Plate.edge(" in main, f"{p.parent}/main.qml must take its plate from Plate.js")
check("-input scripts/qml/tst_bar_plate.qml" in (ROOT / ".github/workflows/checks.yml").read_text(), "checks.yml does not run tst_bar_plate.qml")
grids = [ROOT / d / "contents/ui/PixelGrid.qml" for d in ("desktop/plasma-spaces", "desktop/plasma-launcher")]
check(all(p.is_file() for p in grids) and len({p.read_bytes() for p in grids}) == 1, "PixelGrid.qml copies differ")

nets = [ROOT / p / "Internet.qml" for p in ("desktop/plasma-statuspill/contents/ui", "desktop/plasma-quicksettings/contents/ui/backend")]
check(all(p.is_file() for p in nets) and len({p.read_bytes() for p in nets}) == 1, "Internet.qml copies differ")

# 2. no leftover readers of the retired file
for p in (ROOT / "desktop").rglob("*.qml"):
    check("nizho-accent" not in p.read_text(), f"{p} still reads nizho-accent")
    # On a screen at 125 % this is 2, and only on a real Wayland desktop, so no test without one sees it.
    check(not any("Screen.devicePixelRatio" in line.split("//")[0] for line in p.read_text().splitlines()), f"{p} must use Window.window.devicePixelRatio")

# 3. colour maths
CASES = ["77,180,145", "255,0,0", "79,134,255", "255,255,0", "0,0,0", "garbage", "", "300,0,0", "10,20", "239,68,68,255"]
JS = ROOT / DIRS[0] / "contents/ui/accent.js"


def py_port(s):
    def parse(s):
        m = re.fullmatch(r"\s*(\d{1,3})\s*,\s*(\d{1,3})\s*,\s*(\d{1,3})\s*(?:,\s*\d{1,3}\s*)?", s)
        if not m: return None
        c = [int(x) for x in m.groups()]
        return c if all(v <= 255 for v in c) else None
    def hexs(c): return "#" + "".join("%02x" % max(0, min(255, int(v + 0.5))) for v in c)
    def lum(c):
        r = 0
        for w, v in zip((0.2126, 0.7152, 0.0722), c):
            v /= 255
            r += w * (v / 12.92 if v <= 0.03928 else ((v + 0.055) / 1.055) ** 2.4)
        return r
    c = parse(s)
    acc = hexs(c) if c else "#4db491"
    if not c or c == [77, 180, 145]:
        return acc, "#1f7a5c"
    n = 0
    while 1.05 / (lum(c) + 0.05) < 4.5 and n < 200:
        c = [v * 0.95 for v in c]; n += 1
    return acc, hexs(c)


def luminance(h):
    c = [int(h[i:i + 2], 16) / 255 for i in (1, 3, 5)]
    return sum(w * (v / 12.92 if v <= 0.03928 else ((v + 0.055) / 1.055) ** 2.4) for w, v in zip((0.2126, 0.7152, 0.0722), c))


if shutil.which("node"):
    mode = "node"
    src = JS.read_text().replace(".pragma library", "")
    code = src + "\nconsole.log(JSON.stringify(%s.map(function(s){return [accentOf(s), accentTextOf(s)]})))" % json.dumps(CASES)
    res = json.loads(subprocess.run(["node", "-e", code], capture_output=True, text=True, check=True).stdout)
else:
    mode = "python-port"
    res = [list(py_port(s)) for s in CASES]
print("colour maths via", mode)
for s, (a, t) in zip(CASES, res):
    print(f"  {s!r:18} accent={a} text={t}")
    if s not in ("garbage", "", "10,20") and s != "300,0,0":
        check(1.05 / (luminance(t) + 0.05) >= 4.5 or s == "0,0,0", f"{s}: text {t} below 4.5:1")

by = dict(zip(CASES, res))
check(by["77,180,145"] == ["#4db491", "#1f7a5c"], "green default")
check(by["255,0,0"][0] == "#ff0000", "red accent passes through")
for bad in ("garbage", "", "300,0,0", "10,20"):
    check(by[bad] == ["#4db491", "#1f7a5c"], f"fallback for {bad!r}: {by[bad]}")
check(by["239,68,68,255"][0] == "#ef4444", "alpha component ignored")
check(1.05 / (luminance("#1f7a5c") + 0.05) >= 4.5, "#1f7a5c itself below 4.5:1")

# The tooltip names who is capturing, and a program chooses its own name: "Zoom<!--" would hide "(name given by the app)".
pill = (ROOT / "desktop/plasma-statuspill/contents/ui/main.qml").read_text()
check("toolTipSubText: captureTip" in pill and "toolTipTextFormat: Text.PlainText" in pill, "the pill's tooltip draws tags in a program's name")

print("FAILED" if fails else "OK: %d copies x %d files identical (plus the Crest accent.js), colour maths pass" % (len(DIRS), len(FILES)))
sys.exit(1 if fails else 0)
