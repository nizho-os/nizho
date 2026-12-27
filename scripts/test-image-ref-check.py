"""nizho-image-ref-check against fake `bootc status --json` output; never runs the host's bootc.

    python3 -I scripts/test-image-ref-check.py
"""
import importlib.machinery
import importlib.util
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import time
import unittest

SYSTEM = Path(__file__).resolve().parent.parent / "system"
SCRIPT = SYSTEM / "nizho-image-ref-check"
loader = importlib.machinery.SourceFileLoader("nizho_image_ref_check", str(SCRIPT))
check = importlib.util.module_from_spec(importlib.util.spec_from_loader(loader.name, loader))
sys.dont_write_bytecode = True
loader.exec_module(check)


def entry(reference, transport="registry"):
    return {"image": {"image": {"image": reference, "transport": transport},
                      "version": "44.1", "imageDigest": "sha256:123", "timestamp": None},
            "incompatible": False, "pinned": False, "ostree": {"checksum": "123"}}


def host(booted, staged=None):
    return json.dumps({"apiVersion": "org.containers.bootc/v1", "kind": "BootcHost",
                       "spec": {"bootOrder": "default"},
                       "status": {"booted": booted, "staged": staged, "rollback": None}})


class ParsingTest(unittest.TestCase):
    def test_the_published_image_gives_no_warning(self):
        for reference in ("ghcr.io/nizho-os/nizho:latest", "ghcr.io/nizho-os/nizho",
                          "ghcr.io/nizho-os/nizho:candidate", "ghcr.io/nizho-os/nizho@sha256:abc",
                          "ghcr.io/nizho-os/nizho-nvidia:latest", "ghcr.io/nizho-os/nizho-nvidia@sha256:abc"):
            self.assertIsNone(check.warning_for(host(entry(reference))), reference)

    def test_the_iso_copy_gives_the_warning_with_the_documented_command(self):
        text = check.warning_for(host(entry("localhost/nizho:dev", "containers-storage")))
        self.assertTrue(text.startswith("This computer is not set to receive Nizho updates."))
        self.assertIn('"localhost/nizho:dev"', text)
        self.assertTrue(text.endswith("\nsudo bootc switch ghcr.io/nizho-os/nizho:latest"))

    def test_other_images_and_look_alikes_give_the_warning(self):
        for reference in ("ghcr.io/nizho-os/nizho-other:latest", "ghcr.io/someone/nizho:latest",
                          "ghcr.io/someone/nizho-nvidia:latest",
                          "quay.io/nizho-os/nizho:latest", "localhost:5000/nizho:dev",
                          "ghcr.io/nizho-os/nizho/extra:latest"):
            self.assertIsNotNone(check.warning_for(host(entry(reference))), reference)

    def test_the_right_name_from_local_storage_gives_the_warning(self):
        self.assertIsNotNone(check.warning_for(host(entry("ghcr.io/nizho-os/nizho:latest", "containers-storage"))))

    def test_a_switch_waiting_for_a_restart_counts(self):
        booted = entry("localhost/nizho:dev", "containers-storage")
        self.assertIsNone(check.warning_for(host(booted, entry("ghcr.io/nizho-os/nizho:latest"))))
        away = host(entry("ghcr.io/nizho-os/nizho:latest"), entry("localhost/nizho:dev", "containers-storage"))
        self.assertIsNotNone(check.warning_for(away))

    def test_anything_unreadable_gives_no_warning(self):
        for text in ("", "not json", "[]", "{}", '{"status": null}', host(None),
                     host({"image": None, "incompatible": False, "pinned": False}),
                     host({"image": {"image": {"image": 7}}})):
            self.assertIsNone(check.warning_for(text), text)

    def test_repository_strips_tag_and_digest_but_not_a_registry_port(self):
        self.assertEqual(check.repository("localhost:5000/nizho:dev"), "localhost:5000/nizho")
        self.assertEqual(check.repository("ghcr.io/nizho-os/nizho:latest@sha256:abc"), "ghcr.io/nizho-os/nizho")


class RunTest(unittest.TestCase):
    def run_script(self, bootc_body, existing=None):
        with tempfile.TemporaryDirectory(prefix="nizho-image-ref-test-") as tmp:
            root = Path(tmp)
            (root / "bin").mkdir()
            if bootc_body is not None:
                (root / "status.json").write_text(bootc_body)
                fake = root / "bin" / "bootc"
                fake.write_text('#!/bin/sh\necho "$*" > "$TEST_ARGS"\ncat "$TEST_STATUS"\nexit "${TEST_EXIT:-0}"\n')
                fake.chmod(0o755)
            (root / "bin" / "cat").symlink_to("/usr/bin/cat")
            (root / "bin" / "sh").symlink_to("/bin/sh")
            warning = root / "run" / "nizho" / "image-ref-warning"
            if existing is not None:
                warning.parent.mkdir(parents=True)
                warning.write_text(existing)
            env = {"PATH": str(root / "bin"), "NIZHO_IMAGE_REF_WARNING": str(warning),
                   "NIZHO_BOOTC_STATUS": str(root / "run" / "nizho" / "bootc-status.json"),
                   "TEST_STATUS": str(root / "status.json"), "TEST_ARGS": str(root / "args"),
                   "TEST_EXIT": "1" if bootc_body == "fail" else "0"}
            r = subprocess.run([sys.executable, "-I", str(SCRIPT)], env=env, capture_output=True, text=True, timeout=20)
            args = (root / "args").read_text().strip() if (root / "args").exists() else None
            return r, (warning.read_text() if warning.exists() else None), args

    def test_wrong_image_writes_the_warning_file_and_the_journal_line(self):
        r, written, args = self.run_script(host(entry("localhost/nizho:dev", "containers-storage")))
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertEqual(args, "status --json --format-version=1")
        self.assertIn("not set to receive Nizho updates", written)
        self.assertIn("sudo bootc switch ghcr.io/nizho-os/nizho:latest", written)
        self.assertIn("<4>nizho-image-ref-check: This computer is not set to receive Nizho updates.", r.stderr)

    def test_right_image_writes_nothing_and_removes_an_old_warning(self):
        r, written, _ = self.run_script(host(entry("ghcr.io/nizho-os/nizho:latest")), existing="old\n")
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertIsNone(written)

    def test_missing_or_failing_bootc_never_fails_and_writes_nothing(self):
        for body in (None, "fail", "not json"):
            r, written, _ = self.run_script(body)
            self.assertEqual(r.returncode, 0, r.stderr)
            self.assertIsNone(written)
            self.assertIn("nothing checked", r.stderr)

    def test_it_never_runs_bootc_switch(self):
        self.assertNotIn('"switch"', SCRIPT.read_text().split('"""', 2)[2])


class PublishedStatusTest(unittest.TestCase):
    """What nizho-bootc-status.service wrote is used when it is from this start and only root could write it."""
    WRONG, RIGHT = "localhost/nizho:dev", "ghcr.io/nizho-os/nizho:latest"

    def setUp(self):
        tmp = tempfile.TemporaryDirectory(prefix="nizho-image-ref-test-")
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.folder = self.root / "run" / "nizho"
        self.file = self.folder / "bootc-status.json"
        self.asked = self.root / "asked"
        self.folder.mkdir(parents=True)
        (self.root / "usr/bin").mkdir(parents=True)
        self.bootc(self.WRONG)

    def bootc(self, reference):
        (self.root / "status.json").write_text(host(entry(reference, "containers-storage" if reference == self.WRONG
                                                          else "registry")))
        fake = self.root / "usr/bin/bootc"
        fake.write_text(f"#!/bin/sh\necho x >> '{self.asked}'\ncat '{self.root}/status.json'\n")
        fake.chmod(0o755)

    def times_asked(self):
        return len(self.asked.read_text().split()) if self.asked.exists() else 0

    def env(self):
        return {"PATH": f"{self.root}/usr/bin:/usr/bin:/bin", "NIZHO_ROOT": str(self.root),
                "NIZHO_BOOTC_STATUS": str(self.file), "NIZHO_IMAGE_REF_WARNING": str(self.folder / "image-ref-warning")}

    def reference_check(self):
        """True when it used the file (which names the right image; bootc names the wrong one)."""
        r = subprocess.run([sys.executable, "-I", str(SCRIPT)], env=self.env(), capture_output=True, text=True, timeout=20)
        self.assertEqual(r.returncode, 0, r.stderr)
        return not (self.folder / "image-ref-warning").exists()

    def trust_check(self):
        r = subprocess.run([sys.executable, "-I", str(SYSTEM / "nizho-update-trust"), "check"], env=self.env(),
                           capture_output=True, text=True, timeout=20)
        self.assertNotIn("Could not read which image", r.stdout)
        return self.WRONG not in r.stdout

    def both(self):
        for check in (self.reference_check, self.trust_check):
            with self.subTest(check.__name__):
                before = self.times_asked()
                used_the_file = check()
                yield used_the_file, self.times_asked() - before

    def publish(self):
        self.folder.chmod(0o755)
        self.file.unlink(missing_ok=True)
        self.file.write_text(host(entry(self.RIGHT)))
        self.file.chmod(0o644)

    def test_a_good_file_is_used_and_bootc_is_not_asked(self):
        self.publish()
        for result in self.both():
            self.assertEqual(result, (True, 0))

    def test_a_file_that_may_be_old_or_written_by_a_user_is_not_used(self):
        now = time.time()
        started = now - time.clock_gettime(time.CLOCK_BOOTTIME)

        def link():
            self.file.rename(self.root / "elsewhere")
            self.file.symlink_to(self.root / "elsewhere")
        for what, spoil in {
            "missing": self.file.unlink,
            "from before the last start": lambda: os.utime(self.file, (now, started - 60)),
            "older than the hourly refresh": lambda: os.utime(self.file, (now, now - 3960)),
            "from the future": lambda: os.utime(self.file, (now, now + 600)),
            "writable by a group": lambda: self.file.chmod(0o664),
            "writable by everyone": lambda: self.file.chmod(0o646),
            "in a folder everyone can write": lambda: self.folder.chmod(0o777),
            "a link": link,
        }.items():
            self.publish()
            spoil()
            for result in self.both():
                with self.subTest(what):
                    self.assertEqual(result, (False, 1))

    def test_a_file_of_another_user_is_not_used(self):
        self.publish()
        self.assertIsNotNone(check.published_status(str(self.file)))
        real, check.os.geteuid = os.geteuid, lambda: os.getuid() + 1
        self.addCleanup(setattr, check.os, "geteuid", real)
        if os.getuid() != 0:
            self.assertIsNone(check.published_status(str(self.file)))

    def test_one_start_asks_bootc_once(self):
        self.bootc(self.RIGHT)
        unit = (SYSTEM / "systemd/nizho-bootc-status.service").read_text()
        command = re.search(r"^ExecStart=/bin/sh -c '(.*)'$", unit, re.M).group(1).replace("/run/nizho", str(self.folder))
        subprocess.run(["/bin/sh", "-c", command], env=self.env(), check=True, timeout=20)
        self.assertTrue(self.reference_check())
        subprocess.run([sys.executable, "-I", str(SYSTEM / "nizho-update-trust"), "boot"], env=self.env(), check=True,
                       capture_output=True, timeout=20)
        self.assertEqual(self.times_asked(), 1)
        # Both wait for the status service, and the timer adds no run of its own at start.
        for name in ("nizho-image-ref-check", "nizho-update-trust"):
            lines = (SYSTEM / f"systemd/{name}.service").read_text().splitlines()
            self.assertIn("After=nizho-bootc-status.service", lines)
            self.assertIn("Wants=nizho-bootc-status.service", lines)
        timer = (SYSTEM / "systemd/nizho-bootc-status.timer").read_text()
        self.assertNotRegex(timer, r"(?m)^On(Boot|Startup|Active)Sec=")

    def test_without_the_file_the_trust_check_asks_bootc_once_in_a_whole_run(self):
        subprocess.run([sys.executable, "-I", str(SYSTEM / "nizho-update-trust"), "boot"], env=self.env(), check=True,
                       capture_output=True, timeout=20)
        self.assertEqual(self.times_asked(), 1)


if __name__ == "__main__":
    unittest.main()
