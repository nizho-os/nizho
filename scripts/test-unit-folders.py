#!/usr/bin/env python3
"""A unit with ReadWritePaths= (or BindPaths=) fails with 226/NAMESPACE when one of the folders is missing:
systemd builds the unit's view of the disk before ExecStartPre= runs, also for a "+" line, so the unit cannot
make the folder itself. Every such folder under /var must be made earlier: by the unit's own StateDirectory=
(and the like), or by a tmpfiles.d line of ours, or it carries "-" (leave it out when missing).

    python3 -I scripts/test-unit-folders.py
"""
import re
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
BUILD = (ROOT / "Containerfile").read_text()
KEYS = ("ReadWritePaths", "ReadOnlyPaths", "BindPaths", "BindReadOnlyPaths")
OWN = {"StateDirectory": "/var/lib", "CacheDirectory": "/var/cache", "LogsDirectory": "/var/log"}


def units():
    found = [p for p in ROOT.rglob("*") if p.is_file() and ".git" not in p.parts and "target" not in p.parts
             and (p.suffix in (".service", ".socket") or (p.suffix == ".conf" and p.parent.name.endswith(".d") and ".service" in p.parent.name))]
    assert len(found) > 20, "the units were not found"
    return found


def tmpfiles():
    """Folders that a tmpfiles.d file of ours, copied into the image, makes at each start."""
    made = set()
    for m in re.finditer(r"^COPY (\S+) /usr/lib/tmpfiles\.d/\S+$", BUILD, re.M):
        for line in (ROOT / m.group(1)).read_text().splitlines():
            f = line.split()
            if len(f) >= 2 and f[0].rstrip("!") in ("d", "D", "v", "q", "Q"):
                made.add(f[1].rstrip("/"))
    return made


class UnitFolders(unittest.TestCase):
    def test_every_folder_a_unit_needs_under_var_is_there_before_the_unit_starts(self):
        made, bad = tmpfiles(), []
        for unit in units():
            lines = [l.strip() for l in unit.read_text().splitlines()]
            own = {f"{base}/{name}" for l in lines for key, base in OWN.items() if l.startswith(key + "=") for name in l.split("=", 1)[1].split()}
            for l in lines:
                key, _, value = l.partition("=")
                if key not in KEYS:
                    continue
                for path in value.split():
                    path = path.split(":")[0]
                    if path.startswith(("-", "+-")) or not path.lstrip("+").startswith("/var/"):
                        continue
                    path = path.lstrip("+").rstrip("/")
                    if path not in own and path not in made:
                        bad.append(f"{unit.relative_to(ROOT)}: {path}")
        self.assertEqual(bad, [], "nothing makes these before the unit starts")

    def test_no_unit_makes_such_a_folder_in_execstartpre(self):
        for unit in units():
            for l in unit.read_text().splitlines():
                if l.startswith("ExecStartPre=") and "mkdir" in l:
                    for path in re.findall(r"/var/\S+", l):
                        self.assertNotIn(path, re.findall(r"^(?:%s)=.*$" % "|".join(KEYS), unit.read_text(), re.M).__str__(),
                                         f"{unit.name}: ExecStartPre runs after the folder is needed")

    def test_the_folder_of_nizhod_and_the_home_check(self):
        unit = (ROOT / "nizhod/nizhod.service").read_text().splitlines()
        # "-": should the folder be missing all the same, nizhod starts without it; a start check needs nizhod.
        self.assertIn("ReadWritePaths=-/var/lib/nizho", unit, "the home-network check, run by nizhod, writes there")
        self.assertIn("/var/lib/nizho", tmpfiles())
        # Users read the list of marks there (nizho-home-network list), so not 0700; root owns it.
        self.assertIn("d /var/lib/nizho 0755 root root -", (ROOT / "system/tmpfiles/nizho-state.conf").read_text().splitlines())
        # tmpfiles runs before sysinit.target; a unit without the default dependencies could start before it.
        self.assertNotIn("DefaultDependencies=no", unit)


if __name__ == "__main__":
    unittest.main()
