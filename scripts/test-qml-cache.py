"""The desktop's QML goes into the image compiled (scripts/make-qml-cache.sh): the step, its place and what it does.

    python3 -I scripts/test-qml-cache.py

The last test needs Qt's qmlcachegen and a program that runs QML (skipped without them). It shows the fault as well: a
file with time 0, as all of /usr in an image, is compiled again at every start and never kept.
"""
import os
import re
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
STEP = ROOT / "scripts" / "make-qml-cache.sh"


def tool(name):
    for d in ("/usr/lib64/qt6/libexec", "/usr/lib/qt6", "/usr/lib/qt6/libexec", "/usr/lib64/qt6/bin", "/usr/lib/qt6/bin"):
        if os.path.isfile(f"{d}/{name}"):
            return f"{d}/{name}"
    return shutil.which(name)


class Cache(unittest.TestCase):
    def test_the_image_does_it_after_every_change_to_the_qml(self):
        text = (ROOT / "Containerfile").read_text()
        at = text.index("make-qml-cache.sh")
        self.assertEqual(text.count("target=/tmp/make-qml-cache.sh"), 1)
        # An old compiled file would win over a newer source, so nothing may touch the QML afterwards.
        after = text[at:]
        self.assertNotRegex(re.sub(r"(?m)^#.*$", "", after.split("\nRUN ", 1)[1]), r"\.qml|/usr/share/plasma|qt6/qml|nizho-crest/|nizho-ribbon-dock/")
        self.assertIn("mark-own-files.py", after)
        self.assertLess(text.index("COPY --from=bins / /"), at)

    def compile(self, d):
        gen = tool("qmlcachegen")
        if not gen:
            self.skipTest("qmlcachegen not installed")
        return subprocess.run(["bash", str(STEP), gen, str(d)], capture_output=True, text=True)

    def test_what_it_writes(self):
        with tempfile.TemporaryDirectory() as tmp:
            d = Path(tmp)
            (d / "in").mkdir()
            (d / "in" / "qmldir").write_text("module In\nprefer :/In/\n")
            for name, text in {"A.qml": "import QtQml\nQtObject { property int a: 1 }\n", "with space.qml": "import QtQml\nQtObject {}\n",
                               "Bad.qml": "import QtQml\nQtObject {\n", "in/B.qml": "import QtQml\nQtObject {}\n"}.items():
                (d / name).write_text(text)
            r = self.compile(d)
            self.assertEqual(r.returncode, 0, r.stderr)
            self.assertEqual(sorted(str(p.relative_to(d)) for p in d.rglob("*") if p.is_file()),
                             ["A.qml", "A.qmlc", "Bad.qml", "in/B.qml", "in/qmldir", "with space.qml", "with space.qmlc"])
            self.assertIn("not compiled: " + str(d / "Bad.qml"), r.stdout)

    def test_a_compiled_file_is_used_and_a_file_without_a_time_is_never_kept(self):
        run = tool("qml")
        if not run:
            self.skipTest("qml not installed")
        with tempfile.TemporaryDirectory() as tmp:
            d = Path(tmp)
            t = d / "T.qml"

            def start(home):
                (d / home).mkdir(exist_ok=True)
                r = subprocess.run([run, str(t)], env={"PATH": "/usr/bin", "HOME": str(d / home), "XDG_RUNTIME_DIR": str(d), "QT_QPA_PLATFORM": "offscreen",
                                                       "QT_FORCE_STDERR_LOGGING": "1"}, capture_output=True, text=True, timeout=30)
                return r.stderr, len(list((d / home).rglob("*.qmlc")))
            source = 'import QtQuick\nItem { Component.onCompleted: { console.log("%s"); Qt.callLater(Qt.quit) } }\n'
            t.write_text(source % "one")
            self.assertEqual(start("normal")[1], 1)
            os.utime(t, (0, 0))
            self.assertEqual(start("image")[1], 0)
            self.compile(d)
            t.write_text(source % "two")            # so that the output tells which of the two ran
            os.utime(t, (0, 0))
            self.assertIn("one", start("image")[0])


if __name__ == "__main__":
    unittest.main(verbosity=1)
