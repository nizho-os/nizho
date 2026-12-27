#!/usr/bin/env python3
"""Ribbon widget colours (desktop/plasma-ribbon-common/Ribbon.js): readable in both looks, receded or not, on any
wallpaper hue, and equal to the approved stills. Runs Ribbon.js with node; pure checks, no display."""
import json
import math
import shutil
import subprocess
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
RIBBON = ROOT / "desktop/plasma-ribbon-common/Ribbon.js"


def run_js(expr):
    src = RIBBON.read_text().replace(".pragma library", "", 1)
    out = subprocess.run(["node", "-e", src + "\nprocess.stdout.write(JSON.stringify(" + expr + "))"],
                         capture_output=True, text=True, timeout=30, check=True)
    return json.loads(out.stdout)


def lum(h):
    def lin(c):
        c /= 255
        return c / 12.92 if c <= 0.04045 else ((c + 0.055) / 1.055) ** 2.4
    r, g, b = (lin(int(h[i:i + 2], 16)) for i in (1, 3, 5))
    return 0.2126 * r + 0.7152 * g + 0.0722 * b


def contrast(a, b):
    la, lb = lum(a), lum(b)
    return (max(la, lb) + 0.05) / (min(la, lb) + 0.05)


# What sits on what, and how much contrast it needs (WCAG 2.2: 4.5:1 text, 3:1 marks and controls).
TEXT = [("hi", "sf"), ("hi", "tile"), ("hi", "tileh"), ("hi", "tilep"), ("hi", "sel"),
        ("lo", "sf"), ("lo", "tile"), ("lo", "tileh"), ("lo", "sel"),
        ("acct", "sf"), ("onfg", "on"), ("onfg", "onh"), ("onacc", "today"), ("inkfg", "ink")]
MARKS = [("mark", "sf"), ("mark", "track"), ("focus", "sf"), ("focus", "tile"), ("edgeh", "sf"),
         ("cam", "sf"), ("cam", "tile"), ("mic", "sf"), ("mic", "tile"), ("scr", "sf"), ("scr", "tile"),
         ("warn", "sf"), ("danger", "sf")]
# Receded: accent marks turn neutral (lo) and the focus ring is not shown (the desktop has no focus then),
# but the dots keep their colour, so they are checked as marks on the tinted card.
RECEDE_MARKS = [("mark", "sf"), ("mark", "track"), ("edgeh", "sf"), ("warn", "sf"), ("danger", "sf")]


@unittest.skipUnless(shutil.which("node"), "node is needed to run Ribbon.js")
class RibbonTokens(unittest.TestCase):
    def check(self, t, pairs, need, label):
        bad = ["%s on %s %.2f" % (fg, bg, contrast(t[fg], t[bg])) for fg, bg in pairs if contrast(t[fg], t[bg]) < need]
        self.assertFalse(bad, "%s below %.1f:1: %s" % (label, need, bad))

    def test_paper_text_and_marks_are_readable_in_both_looks(self):
        for dark in (False, True):
            t = run_js("tokens(%s, false)" % str(dark).lower())
            self.check(t, TEXT, 4.5, "paper dark=%s text" % dark)
            self.check(t, MARKS, 3.0, "paper dark=%s marks" % dark)

    def test_receded_cards_stay_readable_on_every_wallpaper_hue(self):
        hues = list(range(0, 360, 5))
        for dark in (False, True):
            all_t = run_js("[%s].map(function (h) { return tokens(%s, true, h) })"
                           % (",".join(map(str, hues)), str(dark).lower()))
            for hue, t in zip(hues, all_t):
                text = [p for p in TEXT if p[0] not in ("acct", "onacc", "onfg")] + [("onfg", "on"), ("onacc", "today")]
                self.check(t, text, 4.5, "tide dark=%s hue=%d text" % (dark, hue))
                self.check(t, RECEDE_MARKS, 3.0, "tide dark=%s hue=%d marks" % (dark, hue))

    def test_capture_dots_never_change_when_the_card_recedes(self):
        for dark in ("false", "true"):
            for hue in (0, 120, 240, "undefined"):
                a, b = run_js("[tokens(%s, false), tokens(%s, true, %s)]" % (dark, dark, hue))
                for k in ("cam", "mic", "scr"):
                    self.assertEqual(a[k], b[k], (dark, hue, k))

    def test_capture_dots_are_told_apart_on_the_tinted_card_or_get_a_ring(self):
        # Privacy rule 5: on a tinted card a dot under 3:1 must be drawn with its ring. The ring colour (hi) must
        # then reach 3:1 against the card, so the dot is always found.
        for dark in ("false", "true"):
            for hue in range(0, 360, 15):
                t = run_js("tokens(%s, true, %d)" % (dark, hue))
                for k in ("cam", "mic", "scr"):
                    if contrast(t[k], t["sf"]) < 3.0:
                        self.assertGreaterEqual(contrast(t["hi"], t["sf"]), 3.0, (dark, hue, k))

    def test_values_match_the_approved_stills(self):
        stills = ROOT / "design-sources/ribbon-widgets/make.py"
        light, dark = run_js("[tokens(false, true), tokens(true, true)]")
        # The Tide surfaces of the approved recede state (states-v1.png): #D4EFF6 light, #04292A dark.
        self.assertEqual((light["sf"], dark["sf"]), ("#D4EFF6", "#04292A"))
        self.assertEqual((light["tile"], dark["tile"]), ("#C4E1E8", "#13383A"))
        p = run_js("tokens(false, false)")
        self.assertEqual((p["sf"], p["edge"], p["cam"], p["mic"], p["scr"]), ("#FFFFFF", "#D7DAD9", "#019F61", "#C17A00", "#4C8CDD"))
        self.assertEqual(run_js("tokens(true, false)")["sf"], "#1B1D22")
        del stills  # the stills script lives in design-sources (not tracked); the values above are copied from it

    def test_hue_of_inverts_the_tint(self):
        for hue in (10, 95, 200, 333):
            got = run_js("hueOf(fromOklch(0.6, 0.12, %d))" % hue)
            self.assertLess(abs((got - hue + 180) % 360 - 180), 1.0, hue)
        self.assertTrue(math.isfinite(run_js("hueOf('#808080')")))
        # The wallpaper's colour: none for "not known", a grey or a name, else its hue.
        self.assertEqual(run_js("[tintHue(''), tintHue('#808080'), tintHue('#8a8088'), tintHue('red')].filter(function (h) { return h !== undefined }).length"), 0)
        self.assertAlmostEqual(run_js("tintHue('#0B6E4B')"), run_js("hueOf('#0B6E4B')"))

    def test_the_module_is_installed(self):
        qmldir = (ROOT / "desktop/plasma-ribbon-common/qmldir").read_text().split("\n")
        self.assertEqual(qmldir[0], "module org.nizho.ribbon")
        self.assertIn("Ribbon 1.0 Ribbon.js", qmldir)


if __name__ == "__main__":
    unittest.main()
