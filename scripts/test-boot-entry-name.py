#!/usr/bin/env python3
"""The name shim gives a Nizho drive in the computer's own start list. Offline and unprivileged.

    python3 -I scripts/test-boot-entry-name.py

Runs the Containerfile's own step on made-up folders and reads the result the way shim does (rhboot/shim,
fallback.c, try_boot_csv and populate_stanza). A file shim cannot read would leave a computer that has lost its
start list without an entry. The firmware and shim themselves are not started here.
"""
import re
import subprocess
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
FEDORA = "\ufeffshimx64.efi,Fedora,,This is the boot entry for Fedora\n"


def entries(data):
    """(file, label, arguments) of each line, as shim's fallback reads them."""
    text = data.decode("utf-16-le")
    out = []
    for line in re.split(r"[\r\n]+", text[1:] if text[0] == "\ufeff" else text):
        if line:
            file, _, rest = line.partition(",")
            label, _, rest = rest.partition(",")
            assert file and label, "shim would skip this line"
            out.append((file, label, rest.split(",")[0]))
    return out


class BootEntryName(unittest.TestCase):
    def step(self, *files):
        text = (ROOT / "Containerfile").read_text()
        found = re.findall(r"^RUN ((?:.*\\\n)*?.*BOOTX64\.CSV(?:.*\\\n)*.*)\n", text, re.M)
        self.assertEqual(len(found), 1)
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        top = Path(tmp.name)
        (top / "efi").mkdir()
        paths = []
        for i, content in enumerate(files):
            path = top / f"efi/shim/16.1-{i}/EFI/fedora/BOOTX64.CSV"
            path.parent.mkdir(parents=True)
            path.write_bytes(content.encode("utf-16-le"))
            (path.parent / "shimx64.efi").write_bytes(b"signed")
            paths.append(path)
        script = found[0].replace("\\\n", "").replace("/usr/lib/efi", str(top / "efi")).replace("/usr/lib/bootupd", str(top / "bootupd"))
        r = subprocess.run(["sh", "-c", script], capture_output=True, text=True, env={"PATH": "/usr/bin:/bin"})
        return r, paths

    def test_only_the_name_changes(self):
        r, paths = self.step(FEDORA, FEDORA)
        self.assertEqual(r.returncode, 0, r.stderr)
        for path in paths:
            self.assertEqual(path.read_bytes().decode("utf-16-le"), FEDORA.replace(",Fedora,", ",Nizho OS,"))
            self.assertEqual(entries(path.read_bytes()), [("shimx64.efi", "Nizho OS", "")])
            self.assertEqual(path.stat().st_mode & 0o777, 0o644)
            self.assertEqual(sorted(f.name for f in path.parent.iterdir()), ["BOOTX64.CSV", "shimx64.efi"])
            self.assertEqual((path.parent / "shimx64.efi").read_bytes(), b"signed")

    def test_the_build_stops_at_a_file_it_does_not_know(self):
        for files in ((), ("",), ("\ufeffshimx64.efi;Fedora\n",), (FEDORA, "\ufeffgrubx64.efi,Fedora,,x\n"), (FEDORA + FEDORA[1:],)):
            with self.subTest(files=files):
                self.assertNotEqual(self.step(*files)[0].returncode, 0)

    def test_it_is_not_the_name_the_installer_looks_for(self):
        # An entry called exactly "Nizho" is one the installer made: bootupd deletes it before it adds its own, and the
        # installer wants to find one of them. A stick that was tried before must not count as that.
        # The installer takes its entry's name from /etc/system-release, without " release ...".
        self.assertIn('"--label", &p.entry_label]', (ROOT / "nizho-install/src/apply.rs").read_text())
        self.assertIn('s.split(" release")', (ROOT / "nizho-install/src/plan.rs").read_text())
        self.assertIn("printf 'Nizho release", (ROOT / "Containerfile").read_text())
        _, (path,) = self.step(FEDORA)
        self.assertNotEqual(entries(path.read_bytes())[0][1].lower(), "nizho")


if __name__ == "__main__":
    unittest.main()
