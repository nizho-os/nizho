#!/usr/bin/env python3
"""Check that Nizho's version is written in one place, the file VERSION, offline.

    python3 -I scripts/test-version.py

The image takes everything it shows from that file: /usr/lib/nizho-release (Settings, Updates, start menu, hardware
report) and the name in /usr/lib/os-release. The test runs the Containerfile's own step on a copy of Fedora's file.
"Preview" is the version today: the name is "Nizho Preview", with no number; the build number beside it tells two apart.
While the version is a preview, the pages, documents and windows in the repository may not call Nizho 1.0 or a daily
driver, and the places that name the stage have to say Preview. A version without a stage may not be called a preview
any more.
"""
import re
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
VERSION = (ROOT / "VERSION").read_text(encoding="utf-8")
# "preview", "dp" or "" (finished).
STAGE = "preview" if VERSION.strip() == "Preview" else re.sub("[0-9]", "", VERSION.strip().partition("-")[2])
FEDORA = ('NAME="Fedora Linux"\nVERSION="44 (Forty Four)"\nID=fedora\nVERSION_ID=44\nPRETTY_NAME="Fedora Linux 44 (Forty Four)"\n'
          'LOGO=fedora-logo-icon\nHOME_URL="https://fedoraproject.org/"\nBUG_REPORT_URL="https://bugzilla.redhat.com/"\n')
# Places that name the stage. History (docs/, CHANGELOG.md) may name the older ones.
SHOWN = ["README.md", "desktop/sddm-theme-nizho/Main.qml", "nizho-shell/nizho-install-ui/src/main.rs"]

# What people read: documents, windows, web form texts. Not in it: tests, and records of what was said earlier.
READ = re.compile(r"\.(md|qml|rs|desktop|svg)$|^\.github/ISSUE_TEMPLATE/")
RECORDS = re.compile(r"(^|/)tests?/|^docs/(DP1|DP2|PHASE|RELEASE-NOTES-DP1|TEST-LOG|FIELD-NOTES|DECISIONS)")
TOO_MUCH = re.compile(r"(?i)\bnizho[ -](os )?v?1\.0\b|\bversion 1\.0\b|\bdaily[- ]driv(er|ing)\b|"
                      r"\b(before|in|for|after|until|by|of|from|than|has|is|or|called|reach|reaches|with) v?1\.0(\.[0-9])?(?![0-9%])\b")


def too_much(body):
    """Lines that say more than a preview can: "1.0" as Nizho's version, or "daily driver"."""
    return [l.strip()[:120] for l in body.splitlines() if TOO_MUCH.search(l)]


def text(path):
    return (ROOT / path).read_text(encoding="utf-8")


def tracked():
    out = subprocess.run(["git", "ls-files", "-z"], cwd=ROOT, capture_output=True, check=True).stdout
    return [f for f in out.decode().split("\0") if f]


class VersionTest(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        for folder in ("usr/lib", "etc/xdg"):
            (self.root / folder).mkdir(parents=True)

    def build(self, version):
        """Run the Containerfile's step that names the system, in a folder."""
        step = re.search(r"^COPY VERSION /usr/lib/nizho-release\nRUN ((?:.*\\\n)*.*)\n", text("Containerfile"), re.M)
        self.assertIsNotNone(step, "the Containerfile does not take the version from the file VERSION")
        (self.root / "usr/lib/nizho-release").write_text(version)
        (self.root / "usr/lib/os-release").write_text(FEDORA)
        script = re.sub(r"(?<![\w}>])/(usr|etc)/", rf"{self.root}/\1/", step.group(1))
        done = subprocess.run(["sh", "-c", script], capture_output=True, text=True)
        names = dict(l.split("=", 1) for l in (self.root / "usr/lib/os-release").read_text().splitlines())
        return done.returncode, {k: v.strip('"') for k, v in names.items()}

    def test_the_file_holds_one_version(self):
        self.assertRegex(VERSION, r"\A(Preview|[0-9]+\.[0-9]+(\.[0-9]+)?(-dp[0-9]+|-preview)?)\n\Z")

    def test_the_image_shows_the_version_of_the_file(self):
        for version, pretty in (("0.1.0-dp1", "Nizho 0.1.0-dp1 (Developer Preview 1)"),
                                ("Preview", "Nizho Preview"), ("0.9-preview", "Nizho Preview 0.9"), ("0.9.1-preview", "Nizho Preview 0.9.1"),
                                ("1.0", "Nizho 1.0"), ("1.0.1", "Nizho 1.0.1")):
            status, names = self.build(version + "\n")
            self.assertEqual(status, 0, version)
            self.assertEqual((names["NAME"], names["VERSION"], names["PRETTY_NAME"]), ("Nizho", version, pretty))
            self.assertEqual((names["ID"], names["VERSION_ID"]), ("fedora", "44"), "tools read these two")
            self.assertEqual((self.root / "usr/lib/nizho-release").read_text(), version + "\n")
            # Without this KDE's About page shows Fedora's number after the name ("Nizho 44").
            self.assertIn("UseOSReleaseVersion=true\n", (self.root / "etc/xdg/kcm-about-distrorc").read_text())

    def test_a_version_that_is_no_version_stops_the_build(self):
        for version in ("", "\n", "1\n", "1.0 beta\n", "v1.0\n", "0.9-previe\n", "preview\n", "Preview 2\n", "Previews\n", "0.9-preview1\n", "1.0/x\n", "1.0\n1.1\n", '1.0"\n'):
            self.assertNotEqual(self.build(version)[0], 0, repr(version))

    def test_no_second_place_in_the_build_holds_the_version(self):
        number = VERSION.strip()
        written = r"0\.1\.0-dp1"
        if number != "Preview":  # "Nizho Preview" is the name, and may be written anywhere
            written += rf"|nizho[ -](release )?v?{re.escape(number)}\b"
        for f in tracked():
            if f == "Containerfile" or f.startswith((".github/workflows/", "system/")):
                body = (ROOT / f).read_text(encoding="utf-8", errors="ignore")
                self.assertIsNone(re.search(f"(?i){written}", body), f)

    def test_the_readme_names_this_version(self):
        if VERSION == "Preview\n":
            self.assertIn('<p align="center">Nizho Preview · ', text("README.md"))
            return
        shown = re.search(r'<p align="center">Version (\S+) ·', text("README.md"))
        self.assertIsNotNone(shown)
        number, _, stage = VERSION.strip().partition("-")
        said, _, said_stage = shown.group(1).partition("-")
        self.assertTrue(stage == said_stage and (number == said or number.startswith(said + ".")),
                        f"README says {shown.group(1)}, VERSION says {VERSION.strip()}")

    def test_the_places_that_name_the_stage_name_this_one(self):
        old = r"(Version \S+|Nizho|this) · Developer Preview|in this Developer Preview"
        wrong = {"dp": None, "preview": old, "": old + r"|Nizho Preview\b|-preview ·"}[STAGE]
        for f in SHOWN if wrong else []:
            self.assertEqual([l.strip()[:120] for l in text(f).splitlines() if re.search(wrong, l, re.I)], [], f)
        if STAGE == "preview":
            self.assertIn('text: "Nizho Preview"', text(SHOWN[1]), "the sign-in page")
            self.assertIn("This is Nizho Preview, for spare computers and virtual machines.", text(SHOWN[2]), "the installer")

    def test_a_preview_is_not_called_1_0_or_a_daily_driver(self):
        if not STAGE:
            self.skipTest("this version is not a preview")
        found = {f: too_much((ROOT / f).read_text(encoding="utf-8", errors="ignore")) for f in tracked()
                 if READ.search(f) and not RECORDS.search(f) and (ROOT / f).is_file()}
        self.assertGreater(len(found), 300, "too few files looked at")
        self.assertEqual({f: lines for f, lines in found.items() if lines}, {})

    def test_that_check_finds_the_words_and_leaves_other_numbers(self):
        for line in ("Nizho 1.0 is here", "nizho-1.0-20270120.iso", "Version 1.0 · GPL-3.0", "Not before 1.0.", "a daily driver",
                     "your daily-driver laptop", "One file in 1.0; more later", "Repairs come with 1.0.1"):
            self.assertEqual(too_much(line), [line])
        for line in ("Nizho Preview 0.9", "opacity: 1.0", "Design System v1.0", "gst-launch-1.0", 'xml version="1.0"', "from 1.05 to 1.10",
                     "What a daily-use desktop needs", "zoom of 1.0%"):
            self.assertEqual(too_much(line), [])

    def test_this_check_runs_in_ci(self):
        body = text(".github/workflows/checks.yml")
        self.assertIn("run: python3 -I scripts/test-version.py", body)
        self.assertEqual(body.count('- "scripts/test-version.py"'), 2)
        self.assertEqual(body.count('- "VERSION"'), 2)


if __name__ == "__main__":
    sys.exit(unittest.main(verbosity=1))
