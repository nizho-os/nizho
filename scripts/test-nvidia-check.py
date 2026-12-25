#!/usr/bin/env python3
"""greenboot's NVIDIA driver check (nvidia/greenboot/23_nizho_nvidia.sh) against a fake sysfs,
mokutil, grub2-editenv, bootc and sleep. Nothing reads this computer's hardware; time is counted
in recorded sleeps.

    python3 -I scripts/test-nvidia-check.py
"""
import json
import os
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parent.parent / "nvidia" / "greenboot" / "23_nizho_nvidia.sh"

SLEEP = '#!/bin/bash\necho "$1" >> "$TEST_DIR/sleeps"\n'
# mokutil 0.7.2 (Fedora 44) exits 0 for "is not enrolled" and 1 for "is already enrolled";
# newer source swaps them. The check must go by the words.
MOKUTIL = r"""#!/bin/bash
case "$1" in
    --sb-state) printf '%b\n' "$TEST_SB" ;;
    --test-key)
        echo "$2" >> "$TEST_DIR/asked"
        case "$TEST_KEY" in
            enrolled) echo "$2 is already enrolled"; exit "${TEST_KEY_STATUS:-1}" ;;
            waiting) echo "$2 is already in the enrollment request"; exit 1 ;;
            *) echo "$2 is not enrolled"; exit "${TEST_KEY_STATUS:-0}" ;;
        esac ;;
esac
"""
GRUB = '#!/bin/bash\n[ "$TEST_TRIAL" = 1 ] && echo "greenboot_next_deployment_id=sha256:test"\necho boot_success=0\n'
BOOTC = '#!/bin/bash\n[ -f "$TEST_DIR/bootc.json" ] || exit 1\ncat "$TEST_DIR/bootc.json"\n'
DEFAULT_IMAGE, NVIDIA_IMAGE = "ghcr.io/nizho-os/nizho:latest", "ghcr.io/nizho-os/nizho-nvidia:latest"
UPDATE, PREVIOUS = "sha256:test", "sha256:previous"   # UPDATE is what the fake grub2-editenv names
ON, OFF = "SecureBoot enabled", "SecureBoot disabled"
SHIM_OFF = "SecureBoot enabled\\nSecureBoot validation is disabled in shim"

NV = ("0x10de", "0x030000")      # NVIDIA, VGA controller
NV3D = ("0x10de", "0x030200")    # NVIDIA, 3D controller (hybrid laptops)
AMD = ("0x1002", "0x030000")
NV_AUDIO = ("0x10de", "0x040300")


def bootc_status(booted, previous):
    def slot(image, digest):
        return {"image": {"image": {"image": image, "transport": "registry"}, "imageDigest": digest}}
    return json.dumps({"status": {"booted": slot(NVIDIA_IMAGE, booted),
                                  "rollback": slot(previous, PREVIOUS) if previous else None}})


def run_check(devices, sb=ON, key="enrolled", trial=True, mokutil=True, lockdown=None, key_status=None,
              previous=DEFAULT_IMAGE, booted=UPDATE, worked=None, old_result=None, image_cert=None, boot_vga=()):
    """devices: list of (vendor, class, driver or None). previous: the image of the version to go
    back to, None for no such version, "unreadable" for no answer from bootc. worked: what the
    file that remembers the last version with a working driver holds.
    Returns (result, seconds slept, file text, that file's text afterwards)."""
    with tempfile.TemporaryDirectory(prefix="nizho-nv-test-") as tmp:
        d = Path(tmp)
        bin_ = d / "bin"
        bin_.mkdir()
        fakes = [("sleep", SLEEP), ("grub2-editenv", GRUB), ("bootc", BOOTC),
                 # Records the request and returns at once, as --no-block does; the load itself
                 # (a modprobe that never comes back, here) is not waited for.
                 ("systemd-run", '#!/bin/bash\necho "$*" >> "$TEST_DIR/systemd-run"\n'),
                 ("modprobe", '#!/bin/bash\necho "$*" >> "$TEST_DIR/modprobe"\nexec sleep 600\n'),
                 ("python3", f'#!/bin/bash\nexec "{sys.executable}" "$@"\n')]
        fakes += [("mokutil", MOKUTIL)] if mokutil else []
        for name, body in fakes:
            (bin_ / name).write_text(body)
            (bin_ / name).chmod(0o755)
        for tool in ("bash", "cat", "basename", "dirname", "mkdir", "readlink", "grep", "sed"):
            (bin_ / tool).symlink_to(shutil.which(tool))
        (d / "sleeps").touch()
        if previous != "unreadable":
            (d / "bootc.json").write_text(bootc_status(booted, previous))
        pci = d / "sys" / "bus" / "pci" / "devices"
        pci.mkdir(parents=True)
        for i, (vendor, cls, driver) in enumerate(devices):
            dev = pci / f"0000:0{i}:00.0"
            dev.mkdir()
            (dev / "vendor").write_text(vendor + "\n")
            (dev / "class").write_text(cls + "\n")
            if i in boot_vga:
                (dev / "boot_vga").write_text("1\n")
            elif cls.startswith("0x0300"):
                (dev / "boot_vga").write_text("0\n")
            if driver:
                (d / "drivers" / driver).mkdir(parents=True, exist_ok=True)
                (dev / "driver").symlink_to(d / "drivers" / driver)
        if lockdown:
            (d / "sys" / "kernel" / "security").mkdir(parents=True)
            (d / "sys" / "kernel" / "security" / "lockdown").write_text(lockdown + "\n")
        result = d / "state" / "nvidia-check.txt"
        marker = d / "state" / "nvidia-worked"
        if worked is not None or old_result is not None:
            result.parent.mkdir()
        if worked is not None:
            marker.write_text(worked + "\n")
        if old_result is not None:
            result.write_text(old_result + "\n")
        env = {"PATH": str(bin_), "TEST_DIR": str(d), "TEST_SB": sb, "TEST_KEY": key,
               "TEST_TRIAL": "1" if trial else "0", "NIZHO_NVIDIA_SYSFS": str(d / "sys"),
               "NIZHO_NVIDIA_RESULT": str(result), "NIZHO_NVIDIA_CERT": str(d / "cert.der"),
               "NIZHO_NVIDIA_WORKED": str(marker)}
        if image_cert is not None:
            # As on a real NVIDIA image: no override, the image's own certificate may be there.
            del env["NIZHO_NVIDIA_CERT"]
            env["NIZHO_NVIDIA_IMAGE_CERT"] = str(d / "image-cert.der")
            if image_cert:
                (d / "image-cert.der").write_text("the certificate this image was signed for\n")
        if key_status is not None:
            env["TEST_KEY_STATUS"] = str(key_status)
        # "-C" as greenboot runs it: ">" must not be what replaces an existing file.
        r = subprocess.run([str(bin_ / "bash"), "-C", str(SCRIPT)], env=env, capture_output=True, text=True,
                           timeout=20)
        slept = sum(int(x) for x in (d / "sleeps").read_text().split())
        run_check.asked = (d / "asked").read_text().split("\n")[:-1] if (d / "asked").exists() else []
        run_check.asked = [a.replace(str(d), "") for a in run_check.asked]
        run_check.loaded = (d / "systemd-run").read_text().split("\n")[:-1] if (d / "systemd-run").exists() else []
        run_check.modprobe_ran = (d / "modprobe").exists()
        return (r, slept, result.read_text() if result.exists() else None,
                marker.read_text().strip() if marker.exists() else None)


def run_check_kargs():
    import tomllib
    return tomllib.loads((SCRIPT.parents[1] / "30-nizho-nvidia.toml").read_text())["kargs"]


class NvidiaCheckTest(unittest.TestCase):
    def test_a_card_left_without_any_driver_gets_nouveau_when_the_start_stays(self):
        # Secure Boot off, key not enrolled, an older card, no update on trial: the start is not
        # counted as failed, so nothing else would ever give the card a driver.
        stays = (dict(sb=OFF, previous=NVIDIA_IMAGE), dict(key="missing", previous=NVIDIA_IMAGE),
                 dict(trial=False), dict(previous=None), dict(previous=NVIDIA_IMAGE))
        for kwargs in stays:
            r, _, written, _ = run_check([AMD + ("amdgpu",), NV3D + (None,)], **kwargs)
            self.assertEqual(r.returncode, 0, kwargs)
            self.assertEqual(run_check.loaded,
                             ["--no-block --collect --quiet --unit=nizho-nvidia-nouveau modprobe nouveau"], kwargs)
            self.assertFalse(run_check.modprobe_ran, "the check never runs or waits for the load itself")
            self.assertIn("asked for the open nouveau driver", r.stdout)
            self.assertTrue(written.startswith("FAIL"), "the result still says what is wrong")
        # Not when the start is counted as failed (the computer restarts and goes back) ...
        r, _, _, _ = run_check([NV + (None,)], sb=OFF, previous=DEFAULT_IMAGE)
        self.assertEqual((r.returncode, run_check.loaded), (1, []))
        # ... nor when a driver has the card: nvidia, a virtual machine's stand-in, or nouveau itself.
        for driver in ("nvidia", "vfio-pci", "pci-stub", "nouveau"):
            run_check([NV + (driver,)], previous=NVIDIA_IMAGE)
            self.assertEqual(run_check.loaded, [], driver)
        run_check([AMD + ("amdgpu",)])
        self.assertEqual(run_check.loaded, [])

    def test_nouveau_is_not_loaded_when_the_nvidia_card_runs_the_screen(self):
        # The desktop ends when its main graphics device is taken away. So: not when the
        # firmware started the screen on the NVIDIA card, and not when no other card has a driver.
        cases = (dict(devices=[AMD + ("amdgpu",), NV + (None,)], boot_vga=(1,)),   # screen on the NVIDIA card
                 dict(devices=[NV + (None,)]),                                      # the only card
                 dict(devices=[NV + (None,)], boot_vga=(0,)),
                 dict(devices=[AMD + (None,), NV3D + (None,)]),                     # the other card has no driver
                 dict(devices=[NV + ("nvidia",), NV3D + (None,)]))                  # the "other" card is NVIDIA too
        for case in cases:
            r, _, written, _ = run_check(case["devices"], key="missing", previous=NVIDIA_IMAGE,
                                         boot_vga=case.get("boot_vga", ()))
            self.assertEqual((r.returncode, run_check.loaded), (0, []), case)
            self.assertIn("was not loaded (the desktop would end)", r.stdout)
        # A laptop: Intel or AMD runs the screen, the NVIDIA chip is a second device.
        for other in (AMD + ("amdgpu",), ("0x8086", "0x030000", "i915")):
            run_check([other, NV3D + (None,)], key="missing", previous=NVIDIA_IMAGE, boot_vga=(0,))
            self.assertEqual(len(run_check.loaded), 1, other)

    def test_a_load_that_never_comes_back_does_not_hold_the_check(self):
        # The fake modprobe sleeps for 10 minutes; run_check stops after 20 seconds.
        r, _, _, _ = run_check([AMD + ("amdgpu",), NV3D + (None,)], sb=OFF, previous=NVIDIA_IMAGE)
        self.assertEqual(r.returncode, 0)
        self.assertEqual(len(run_check.loaded), 1)
        text = SCRIPT.read_text()
        self.assertNotRegex(text, r"(?m)^\s*(if )?(timeout \d+ )?modprobe ")
        self.assertIn("systemd-run --no-block ", text)
        self.assertNotIn("nouveau", " ".join(run_check_kargs()).replace("blacklist=nouveau", ""))

    def test_the_key_looked_for_is_the_one_this_image_was_signed_with(self):
        # A test build carries the test certificate; the check must not ask about the release one.
        run_check([NV + (None,)], key="missing", image_cert=True)
        self.assertEqual(run_check.asked, ["/image-cert.der"])
        # An image without its own copy falls back to the default image's certificate.
        run_check([NV + (None,)], key="missing", image_cert=False)
        self.assertEqual(run_check.asked, ["/usr/share/nizho/keys/nizho-kmod.der"])
        text = SCRIPT.read_text()
        self.assertIn("IMAGE_CERT=${NIZHO_NVIDIA_IMAGE_CERT:-/usr/share/nizho-nvidia/module-cert.der}", text)
        containerfile = (SCRIPT.parents[2] / "Containerfile.nvidia").read_text()
        self.assertIn("COPY --from=sign /module-cert.der /usr/share/nizho-nvidia/module-cert.der", containerfile)

    def test_no_nvidia_passes_without_waiting(self):
        r, slept, written, _ = run_check([AMD + ("amdgpu",), NV_AUDIO + ("snd_hda_intel",)], sb=OFF)
        self.assertEqual((r.returncode, slept), (0, 0), r.stderr)
        self.assertIn("no NVIDIA graphics card", written)

    def test_bound_to_nvidia_passes(self):
        r, slept, written, _ = run_check([AMD + ("amdgpu",), NV3D + ("nvidia",)])
        self.assertEqual((r.returncode, slept), (0, 0), r.stderr)
        self.assertTrue(written.startswith("ok"))

    def test_secure_boot_off_is_the_reason_given_and_fails_at_once(self):
        for sb in (OFF, SHIM_OFF):
            r, slept, written, _ = run_check([NV + (None,)], sb=sb, key="enrolled")
            self.assertEqual((r.returncode, slept), (1, 0), sb)
            self.assertIn("Secure Boot is off: the NVIDIA driver cannot load", written, sb)

    def test_secure_boot_off_is_still_the_reason_when_nouveau_took_the_card(self):
        _, _, written, _ = run_check([NV + ("nouveau",)], sb=OFF)
        self.assertIn("Secure Boot is off", written)

    def test_key_not_enrolled_says_so_whatever_the_exit_status_is(self):
        for status in (0, 1):
            r, slept, written, _ = run_check([NV + (None,)], key="missing", key_status=status)
            self.assertEqual((r.returncode, slept), (1, 0))
            self.assertIn("is not enrolled", written)
            self.assertIn("sudo nizho gpu on", written)

    def test_key_waiting_for_the_blue_screen_counts_as_not_enrolled(self):
        _, _, written, _ = run_check([NV + (None,)], key="waiting")
        self.assertIn("is not enrolled", written)

    def test_enrolled_key_waits_the_whole_time_and_blames_something_else(self):
        for status in (0, 1):
            r, slept, written, _ = run_check([NV + (None,)], key="enrolled", key_status=status)
            self.assertEqual((r.returncode, slept), (1, 120))
            self.assertIn("did not take over", written)
            self.assertNotIn("not enrolled", written)
            self.assertEqual(r.stdout.count("FAIL"), 1)

    def test_unknown_secure_boot_state_and_no_mokutil_still_report(self):
        r, slept, written, _ = run_check([NV + (None,)], mokutil=False)
        self.assertEqual((r.returncode, slept), (1, 120))
        self.assertIn("did not take over", written)

    def test_nouveau_fails_at_once(self):
        r, slept, written, _ = run_check([NV + ("nouveau",)])
        self.assertEqual((r.returncode, slept), (1, 0))
        self.assertIn("open nouveau driver", written)

    def test_no_update_on_trial_writes_fail_but_passes(self):
        # A fresh USB stick has no previous version: failing would only restart it again and again.
        for kwargs in ({"sb": OFF}, {"key": "missing"}, {"key": "enrolled"}):
            r, _, written, _ = run_check([NV + (None,)], trial=False, **kwargs)
            self.assertEqual(r.returncode, 0, kwargs)
            self.assertTrue(written.startswith("FAIL:"), written)
            self.assertIn("nothing to go back to", written)

    def test_without_lockdown_secure_boot_and_the_key_are_neither_waited_out_nor_blamed(self):
        for kwargs in ({"sb": OFF}, {"sb": OFF, "key": "missing"}, {"key": "waiting"}):
            r, slept, written, _ = run_check([NV + (None,)], lockdown="[none] integrity confidentiality", **kwargs)
            self.assertEqual((r.returncode, slept), (1, 120), kwargs)
            self.assertIn("did not take over", written, kwargs)
            self.assertNotIn("Secure Boot", written, kwargs)
            self.assertNotIn("not enrolled", written, kwargs)

    def test_lockdown_is_mentioned_when_it_is_on(self):
        _, _, written, _ = run_check([NV + (None,)], lockdown="none [integrity] confidentiality")
        self.assertIn("kernel lockdown is on", written)
        _, _, written, _ = run_check([NV + (None,)], lockdown="[none] integrity confidentiality")
        self.assertNotIn("lockdown is on", written)

    def test_every_nvidia_card_must_be_bound(self):
        r, _, written, _ = run_check([NV + ("nvidia",), NV3D + (None,)], sb=OFF)
        self.assertEqual(r.returncode, 1)
        self.assertTrue(written.startswith("FAIL"))

    def test_an_old_result_is_replaced_although_greenboot_runs_with_noclobber(self):
        r, _, written, _ = run_check([NV + ("nvidia",)], old_result="FAIL: from the start before")
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertTrue(written.startswith("ok"), written)


THINGS_THAT_FOLLOW_THE_COMPUTER = ({"sb": OFF}, {"sb": SHIM_OFF}, {"key": "missing"}, {"key": "waiting"})


class GoingBackTest(unittest.TestCase):
    """An update is on trial and the driver does not have the card. The start counts as failed
    (exit 1, which ends in going back) only when the previous version would be better off."""

    def check(self, want, words, devices=None, **kwargs):
        r, _, written, _ = run_check(devices or [NV + (None,)], **kwargs)
        self.assertEqual(r.returncode, want, (kwargs, written))
        self.assertTrue(written.startswith("FAIL:"), written)
        self.assertIn(words, written)
        return written

    def test_previous_is_the_default_image_goes_back_whatever_the_reason(self):
        # `nizho gpu on` just switched: the open driver ran the card on the default image.
        for kwargs in (*THINGS_THAT_FOLLOW_THE_COMPUTER, {}):
            self.check(1, "The previous version is not the NVIDIA image", previous=DEFAULT_IMAGE, **kwargs)
        self.check(1, "not the NVIDIA image", devices=[NV + ("nouveau",)], previous=DEFAULT_IMAGE)

    def test_secure_boot_off_or_no_key_does_not_go_back_to_another_nvidia_image(self):
        # Also when the driver once worked there: the same thing would stop it again.
        for worked in (None, PREVIOUS):
            for kwargs in THINGS_THAT_FOLLOW_THE_COMPUTER:
                written = self.check(0, "would be stopped by the same thing", previous=NVIDIA_IMAGE,
                                     worked=worked, **kwargs)
                self.assertIn("not counted as failed", written)

    def test_previous_nvidia_image_with_a_working_driver_goes_back(self):
        written = self.check(1, "The driver worked on the previous version", previous=NVIDIA_IMAGE, worked=PREVIOUS)
        self.assertIn("did not take over", written)
        self.check(1, "The driver worked on the previous version", devices=[NV + ("nouveau",)],
                   previous=NVIDIA_IMAGE, worked=PREVIOUS)

    def test_previous_nvidia_image_without_a_working_driver_does_not_go_back(self):
        # An older card the open module does not drive: every version is the same, and failing
        # each update would keep this computer from ever taking one.
        for worked in (None, "sha256:some-older-version", ""):
            written = self.check(0, "not known to have worked on the previous version", previous=NVIDIA_IMAGE,
                                 worked=worked)
            self.assertIn("going back would not help", written)

    def test_a_card_given_to_a_virtual_machine_is_not_a_failure(self):
        for driver in ("vfio-pci", "pci-stub"):
            for previous, worked in ((DEFAULT_IMAGE, None), (NVIDIA_IMAGE, PREVIOUS)):
                r, slept, written, marker = run_check([AMD + ("amdgpu",), NV3D + (driver,)], previous=previous,
                                                      worked=worked)
                self.assertEqual((r.returncode, slept), (0, 0), written)
                self.assertTrue(written.startswith("ok: the NVIDIA graphics card is reserved"), written)
                self.assertEqual(marker, worked, "a card the driver does not run proves nothing about the driver")
        # One card for the desktop, one for the virtual machine.
        r, _, written, marker = run_check([NV + ("nvidia",), NV3D + ("vfio-pci",)])
        self.assertEqual((r.returncode, marker), (0, UPDATE))
        self.assertIn("is running", written)

    def test_no_previous_version_or_no_answer_does_not_fail(self):
        self.check(0, "There is no previous version", previous=None)
        self.check(0, "could not be read", previous="unreadable")
        self.check(0, "could not be read", previous="unreadable", worked=PREVIOUS)

    def test_a_start_that_is_not_the_update_on_trial_does_not_fail(self):
        # GRUB already fell back to the previous version; the other version is not "back".
        self.check(0, "not the update on trial", booted="sha256:fallback", previous=DEFAULT_IMAGE)

    def test_a_working_driver_is_remembered_with_its_version(self):
        for trial in (True, False):
            r, _, _, marker = run_check([NV + ("nvidia",)], trial=trial, previous=NVIDIA_IMAGE, worked="sha256:older")
            self.assertEqual((r.returncode, marker), (0, UPDATE))
        _, _, _, marker = run_check([NV + ("nvidia",)], previous="unreadable", worked="sha256:older")
        self.assertEqual(marker, "sha256:older")

    def test_a_failure_does_not_change_what_is_remembered(self):
        for previous in (DEFAULT_IMAGE, NVIDIA_IMAGE):
            _, _, _, marker = run_check([NV + (None,)], previous=previous, worked=PREVIOUS)
            self.assertEqual(marker, PREVIOUS)

    def test_an_image_whose_name_only_starts_like_ours_is_not_the_nvidia_image(self):
        for image in ("ghcr.io/nizho-os/nizho-nvidia-other:latest", "ghcr.io/someone/nizho-nvidia:latest"):
            self.check(1, "not the NVIDIA image", previous=image, sb=OFF)
        for image in ("ghcr.io/nizho-os/nizho-nvidia", "ghcr.io/nizho-os/nizho-nvidia@sha256:abc",
                      "ghcr.io/nizho-os/nizho-nvidia:candidate"):
            self.check(0, "the same thing", previous=image, sb=OFF)


if __name__ == "__main__":
    unittest.main()
