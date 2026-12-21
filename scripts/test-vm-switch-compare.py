"""vm-switch-compare.py with made-up snapshots: unexplained differences fail, explained ones pass.

    python3 -I scripts/test-vm-switch-compare.py
"""
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

TOOL = Path(__file__).resolve().parent / "vm-switch-compare.py"
BASE = {
    "identity.machine-id": "m1", "identity.hostname": "arka", "accounts.passwd": "p1", "accounts.shadow-line": "s1",
    "files.Documents": "d1", "files.ssh": "k1", "files.keyrings": "r1", "disk.pcr7": "pcr", "net.connection.home.nmconnection": "n1",
    "net.arkad-leftovers": "/etc/a", "net.default-zone": "arkaos", "net.zone-mdns": "1", "net.zone-open": "ssh 8080/tcp", "net.nizho-zone-open": "", "selinux.mode": "Enforcing", "accounts.id-drift": "", "accounts.usr-owner-drift": "",
    "apps.firefox-arka": "ff1", "apps.firefox-nizho": "absent", "look.kdeglobals": "arka-look", "update.image": "ghcr.io/thulasiramk-2310/arka",
    "update.failed-units": "", "update.journal-errors": "0", "resources.free": "900", "setup.sudoers-d": "95-arkaos-oobe",
}


def snap(**changes):
    d = dict(BASE)
    d.update(changes)
    return d


AFTER = dict(BASE, **{"net.arkad-leftovers": "", "net.default-zone": "nizho", "apps.firefox-nizho": "ff1",
                      "look.kdeglobals": "nizho-look", "update.image": "ghcr.io/nizho-os/nizho", "resources.free": "800", "setup.sudoers-d": ""})
ROLLBACK = dict(BASE, **{"apps.firefox-nizho": "ff1", "resources.free": "910"})


def write(tmp, name, data, paths=None):
    p = Path(tmp) / name
    p.write_text("".join("%s\t%s\n" % kv for kv in sorted(data.items())))
    if paths is not None:
        Path(str(p) + ".paths").write_text("".join("%s\t%s\n" % kv for kv in sorted(paths.items())))
    return str(p)


def run(before, after, rollback, bp=None, ap=None, rp=None):
    with tempfile.TemporaryDirectory() as tmp:
        files = [write(tmp, "b", before, bp), write(tmp, "a", after, ap), write(tmp, "r", rollback, rp)]
        return subprocess.run([sys.executable, "-I", str(TOOL), *files], capture_output=True, text=True)


class CompareTest(unittest.TestCase):
    def test_expected_run_passes_and_prints_reasons(self):
        proc = run(BASE, AFTER, ROLLBACK)
        self.assertEqual(proc.returncode, 0, proc.stdout)
        self.assertIn("explained: look.kdeglobals (after)", proc.stdout)
        self.assertIn("0 unexplained", proc.stdout)

    def test_personal_file_changed_after_fails(self):
        proc = run(BASE, dict(AFTER, **{"files.Documents": "changed"}), ROLLBACK)
        self.assertEqual(proc.returncode, 1)
        self.assertIn("UNEXPLAINED: files.Documents (after)", proc.stdout)

    def test_personal_file_changed_after_rollback_fails(self):
        proc = run(BASE, AFTER, dict(ROLLBACK, **{"files.ssh": "changed"}))
        self.assertEqual(proc.returncode, 1)
        self.assertIn("files.ssh (rollback)", proc.stdout)

    def test_look_must_come_back_after_rollback(self):
        proc = run(BASE, AFTER, dict(ROLLBACK, **{"look.kdeglobals": "nizho-look"}))
        self.assertEqual(proc.returncode, 1)
        self.assertIn("look.kdeglobals (rollback)", proc.stdout)

    def test_arkad_leftovers_must_be_gone_on_nizho(self):
        proc = run(BASE, dict(AFTER, **{"net.arkad-leftovers": "/etc/a"}), ROLLBACK)
        self.assertEqual(proc.returncode, 1)
        self.assertIn("does not match what is required", proc.stdout)

    def test_id_drift_of_the_setup_account_only_passes(self):
        ok = dict(AFTER, **{"accounts.id-drift": "group:nizhosetup:1000:977 passwd:nizhosetup:1000:977",
                            "accounts.usr-owner-drift": "/usr/share/nizho/nizhosetup /usr/share/nizho/nizhosetup/.bashrc"})
        proc = run(BASE, ok, ROLLBACK)
        self.assertEqual(proc.returncode, 0, proc.stdout)
        for bad in ("passwd:tester:1000:1001", "passwd:nizhosetup:1000:977 group:wheel:10:11"):
            proc = run(BASE, dict(AFTER, **{"accounts.id-drift": bad}), ROLLBACK)
            self.assertEqual(proc.returncode, 1, bad)
        proc = run(BASE, dict(AFTER, **{"accounts.usr-owner-drift": "/usr/bin/foo"}), ROLLBACK)
        self.assertEqual(proc.returncode, 1)

    def test_unavailable_never_passes_as_empty(self):
        for key in ("net.nizho-zone-open", "update.failed-units", "update.journal-errors"):
            proc = run(BASE, dict(AFTER, **{key: "unavailable"}), ROLLBACK)
            self.assertEqual(proc.returncode, 1, key)

    def test_selinux_must_be_enforcing(self):
        self.assertEqual(run(BASE, dict(AFTER, **{"selinux.mode": "Permissive"}), ROLLBACK).returncode, 1)
        self.assertEqual(run(BASE, AFTER, dict(ROLLBACK, **{"selinux.mode": "Permissive"})).returncode, 1)

    def test_the_nizho_zone_must_stay_closed(self):
        proc = run(BASE, dict(AFTER, **{"net.nizho-zone-open": "ssh"}), ROLLBACK)
        self.assertEqual(proc.returncode, 1)
        self.assertIn("net.nizho-zone-open (after)", proc.stdout)

    def test_arkaos_openings_left_in_the_arkaos_zone_pass(self):
        self.assertEqual(run(BASE, AFTER, ROLLBACK).returncode, 0)

    def test_wrong_update_image_fails(self):
        proc = run(BASE, dict(AFTER, **{"update.image": "ghcr.io/thulasiramk-2310/arka"}), ROLLBACK)
        self.assertEqual(proc.returncode, 1)

    def test_failed_units_fail_even_if_equal_to_before(self):
        bad = dict(BASE, **{"update.failed-units": "foo.service"})
        proc = run(bad, dict(AFTER, **{"update.failed-units": "foo.service"}), dict(ROLLBACK, **{"update.failed-units": "foo.service"}))
        self.assertEqual(proc.returncode, 1)

    def test_firefox_copy_must_equal_arkaos_profile(self):
        proc = run(BASE, dict(AFTER, **{"apps.firefox-nizho": "other"}), ROLLBACK)
        self.assertEqual(proc.returncode, 1)
        self.assertIn("firefox", proc.stdout)

    def test_missing_key_is_a_difference(self):
        after = dict(AFTER)
        del after["identity.machine-id"]
        self.assertEqual(run(BASE, after, ROLLBACK).returncode, 1)

    def test_paths_allowlist(self):
        before = {"./Documents/a": "1", "./.config/kdeglobals": "x"}
        after = {"./Documents/a": "1", "./.config/kdeglobals": "y", "./.local/share/nizho/firefox-profile/p": "z", "./.cache/foo": "c"}
        rollback = dict(before)
        proc = run(BASE, AFTER, ROLLBACK, before, after, rollback)
        self.assertEqual(proc.returncode, 0, proc.stdout)
        proc = run(BASE, AFTER, ROLLBACK, before, dict(after, **{"./Documents/a": "2"}), rollback)
        self.assertEqual(proc.returncode, 1)
        self.assertIn("UNEXPLAINED: changed ./Documents/a (after)", proc.stdout)
        proc = run(BASE, AFTER, ROLLBACK, before, after, {"./.config/kdeglobals": "x"})
        self.assertEqual(proc.returncode, 1)
        self.assertIn("removed ./Documents/a (rollback)", proc.stdout)


if __name__ == "__main__":
    sys.dont_write_bytecode = True
    unittest.main()
