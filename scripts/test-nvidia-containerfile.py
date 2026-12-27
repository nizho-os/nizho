#!/usr/bin/env python3
"""Check Containerfile.nvidia, its scripts and the default image's "no NVIDIA" step, offline.

    python3 -I scripts/test-nvidia-containerfile.py

The first group reads the files. The others run scripts/check-default-image.sh and the key check of
nvidia/rpmfusion-trust.sh against fake dnf, rpm, curl and gpg. Nothing is downloaded or installed,
and this does not build an image: that happens in .github/workflows/nvidia.yml.
"""
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
NVIDIA = ROOT / "nvidia"
TEXT = (ROOT / "Containerfile.nvidia").read_text()
CODE = "\n".join(line for line in TEXT.splitlines() if not line.lstrip().startswith("#"))
STAGES = re.split(r"^FROM ", CODE, flags=re.M)[1:]


def read(path):
    return (ROOT / path).read_text()


class ContainerfileTest(unittest.TestCase):
    def test_no_heredoc(self):
        # The buildah on the CI runner does not support RUN <<'EOF'.
        self.assertNotIn("<<", CODE)

    def test_the_stages(self):
        self.assertEqual([s.split("\n")[0] for s in STAGES],
                         ["${BASE} AS prepare", "prepare AS kmod", "prepare AS sign", "${BASE}"])
        self.assertIsNone(re.search(r"^ARG BASE=", CODE, re.M), "BASE must be given, never a default")

    def test_the_image_records_what_it_was_built_on(self):
        self.assertIn("ARG BASE\n", STAGES[3])
        self.assertIn("/usr/share/nizho-nvidia/build-info.json", STAGES[3])

    def test_the_private_key_is_only_a_build_secret(self):
        uses = [line for line in CODE.splitlines() if "modsign" in line]
        self.assertEqual(uses, ["RUN --network=none --mount=type=secret,id=modsign,target=/run/secrets/modsign "
                                "bash /tmp/nvidia/kmod-sign.sh"])
        self.assertIn(uses[0], STAGES[2], "signing has a stage of its own, which is thrown away")

    def test_nothing_from_rpm_fusion_runs_where_the_key_is(self):
        for stage in (STAGES[0], STAGES[2]):
            self.assertNotIn("rpmfusion", stage.lower())
            self.assertNotIn("kmod-build.sh", stage)
        self.assertEqual(re.findall(r"^COPY --from=(\S+) (\S+) ", STAGES[2], re.M), [("kmod", "/stage")])
        self.assertNotIn("dnf", read("nvidia/kmod-sign.sh"))

    def test_pins_are_the_same_in_both_stages_and_exact(self):
        for name in ("NVIDIA_EVR", "RPMFUSION_FREE_FPR", "RPMFUSION_NONFREE_FPR"):
            values = [re.findall(rf"^ARG {name}=(\S+)$", s, re.M) for s in (STAGES[1], STAGES[3])]
            self.assertEqual(values[0], values[1], name)
            self.assertEqual(len(values[0]), 1, name)
        self.assertRegex(CODE, r"ARG NVIDIA_EVR=3:\d+\.\d+\.\d+-\d+\.fc44\n")
        # Not older than 620.85.02: on Linux 7.3 older drivers lose the card's runtime power-down
        # (NVIDIA/open-gpu-kernel-modules issue 1507).
        version = tuple(int(x) for x in re.search(r"ARG NVIDIA_EVR=3:([\d.]+)-", CODE).group(1).split("."))
        self.assertGreaterEqual(version, (620, 85, 2))
        self.assertIn("ARG RPMFUSION_NONFREE_FPR=79BDB88F9BBF73910FD4095B6A2AF96194843C65\n", CODE)
        self.assertIn("ARG NVIDIA_TOOLKIT_FPR=C95B321B61E88C1809C4F759DDCAE044F796ECB0\n", CODE)
        self.assertRegex(CODE, r"ARG TOOLKIT_VERSION=\d+\.\d+\.\d+-\d+\n")

    def test_every_driver_package_is_pinned(self):
        for script in ("install-driver.sh", "kmod-build.sh"):
            for name in re.findall(r'"((?:xorg-x11-drv-nvidia|akmod-nvidia)[^"]*)"', read(f"nvidia/{script}")):
                self.assertIn("$NVIDIA_EVR", name, script)
        self.assertIn("nvidia-container-toolkit-base-$TOOLKIT_VERSION", read("nvidia/install-container-toolkit.sh"))
        self.assertIn("gpgcheck=1", read("nvidia/install-container-toolkit.sh"))
        self.assertIn("%_with_kmod_nvidia_open 1", read("nvidia/kmod-build.sh"))

    def test_the_final_stage_takes_only_the_module_rpm_and_the_signed_modules(self):
        final = STAGES[3]
        self.assertEqual(re.findall(r"^COPY --from=(\S+) (\S+) ", final, re.M),
                         [("kmod", "/rpms/"), ("sign", "/signed/"), ("sign", "/module-cert.der"),
                          ("prepare", "/modules-before")])
        self.assertLess(final.index("install-driver.sh && \\"), final.index("COPY --from=sign /signed/"),
                        "signed modules must overwrite the installed ones")
        self.assertLess(final.index("COPY --from=sign /signed/"), final.index("bash /tmp/nvidia/configure-image.sh"),
                        "depmod must see the signed modules")

    def test_the_kind_of_module_key_is_always_named_and_reaches_every_check(self):
        # No default: a build that does not say "release" or "test" stops in kmod-prepare.sh.
        self.assertEqual(re.findall(r"^ARG MODULE_KEY.*$", CODE, re.M), ["ARG MODULE_KEY", "ARG MODULE_KEY"])
        self.assertIn('RUN MODULE_KEY="$MODULE_KEY" bash /tmp/nvidia/kmod-prepare.sh', STAGES[0])
        self.assertIn('RUN MODULE_KEY="$MODULE_KEY" bash /tmp/nvidia/check-image.sh', STAGES[3])
        self.assertIn('"module_key": "%s"', STAGES[3])
        prepare, sign, check = (read(f"nvidia/{n}") for n in ("kmod-prepare.sh", "kmod-sign.sh", "check-image.sh"))
        self.assertIn('module_key_kind "${MODULE_KEY:-}"', prepare)
        # The certificate the sign stage uses and the one that ships are the file prepare chose.
        self.assertIn('cp "$keys/$name" "$root/module-cert.der"', prepare)
        self.assertIn("cert=${NIZHO_KMOD_CERT:-/module-cert.der}", sign)
        self.assertIn("cert=$root/usr/share/nizho-nvidia/module-cert.der", check)
        self.assertNotIn("/tmp/keys/nizho-kmod.der", sign)

    def test_the_default_image_carries_only_the_release_certificate(self):
        default = read("Containerfile")
        self.assertIn("COPY keys/nizho-kmod.der /usr/share/nizho/keys/nizho-kmod.der\n", default)
        self.assertNotIn("COPY keys/ ", default)
        self.assertNotIn("kmod-test", "\n".join(l for l in default.splitlines() if not l.startswith("#")))

    def test_the_image_adds_no_kernel_module_but_the_five(self):
        self.assertIn("/modules-before", read("nvidia/kmod-prepare.sh"))
        check = read("nvidia/check-image.sh")
        self.assertIn('allowed_module_path "$rel" "$kver" || fail "the build added a kernel module that is not one of ours', check)
        self.assertIn('comm -13 "$before" -', check)
        self.assertIn('NVIDIA_MODULES="nvidia nvidia-modeset nvidia-drm nvidia-uvm nvidia-peermem"',
                      read("nvidia/verify-module.sh"))

    def test_the_image_check_is_the_last_step(self):
        last = STAGES[3].split("\nRUN ")[-1]
        self.assertTrue(last.startswith('MODULE_KEY="$MODULE_KEY" bash /tmp/nvidia/check-image.sh'), last)
        self.assertIn("bootc container lint", last)

    def test_the_image_is_not_linked_to_the_public_repository(self):
        self.assertIn('LABEL org.opencontainers.image.source=""\n', STAGES[3])

    def test_the_label_says_what_was_tested_and_no_more(self):
        label = re.search(r'^LABEL org.opencontainers.image.description="(.*)"$', CODE, re.M).group(1)
        self.assertIn(" An earlier build was tested on one laptop with an NVIDIA card. ", label)
        self.assertNotRegex(label, r"(?i)not yet tested|works|supported")

    def test_the_licence_of_the_open_module_ships(self):
        notice = read("nvidia/open-kernel-modules-COPYING")
        for words in ("licensed as MIT", "Copyright (c)", "Permission is hereby granted", "MIT/GPLv2"):
            self.assertIn(words, notice)
        target = "/usr/share/licenses/nizho-nvidia/open-kernel-modules-COPYING"
        self.assertIn(f"COPY nvidia/open-kernel-modules-COPYING {target}\n", STAGES[3])
        self.assertIn(target, read("nvidia/check-image.sh"))

    def test_scripts_used_are_copied_first(self):
        for stage in STAGES:
            copied = " ".join(l for l in stage.replace("\\\n", " ").splitlines() if l.startswith("COPY nvidia/"))
            for name in re.findall(r"bash /tmp/nvidia/([a-z-]+\.sh)", stage):
                self.assertIn(f"nvidia/{name}", copied, name)
                for needed in re.findall(r'"\$\(dirname "\$\{BASH_SOURCE\[0\]\}"\)/([a-z-]+\.sh)"',
                                         read(f"nvidia/{name}")):
                    self.assertIn(f"nvidia/{needed}", copied, f"{name} needs {needed}")

    def test_first_apps_shows_the_plain_sign_for_vlc_and_nothing_else_changes(self):
        self.assertIn('plain-first-apps.py" /usr/share/nizho', (NVIDIA / "configure-image.sh").read_text())
        with tempfile.TemporaryDirectory() as tmp:
            folder = Path(tmp)
            shutil.copy(ROOT / "apps" / "first-apps.json", folder)
            shutil.copytree(ROOT / "apps" / "first-apps-icons", folder / "first-apps-icons")
            before = json.loads((folder / "first-apps.json").read_text())
            for _ in range(2):
                subprocess.run([sys.executable, "-I", str(NVIDIA / "plain-first-apps.py"), tmp], check=True,
                               capture_output=True)
            after = json.loads((folder / "first-apps.json").read_text())
            self.assertEqual(len(before), len(after))
            for old, new in zip(before, after):
                self.assertEqual(new, {**old, "icon": ""} if old["id"] == "org.videolan.VLC" else old)
                self.assertTrue(not new["icon"] or (folder / "first-apps-icons" / new["icon"]).is_file())
            self.assertFalse(list((folder / "first-apps-icons").glob("org.videolan*")))

    def test_kernel_options(self):
        import tomllib
        kargs = tomllib.loads(read("nvidia/30-nizho-nvidia.toml"))["kargs"]
        for driver in ("nouveau", "nova_core"):
            self.assertIn(driver, " ".join(kargs))
        self.assertIn("nvidia-drm.modeset=1", kargs)
        self.assertIn("lockdown=integrity", read("system/kernel/10-nizho-hardening.toml"))
        self.assertNotIn("lockdown", " ".join(kargs))

    def test_power_and_unit_settings(self):
        conf = read("nvidia/60-nizho-nvidia.conf")
        self.assertIn("options nvidia NVreg_DynamicPowerManagement=0x02\n", conf)
        self.assertNotIn("options nvidia NVreg_PreserveVideoMemoryAllocations", conf)
        self.assertNotIn("S0ix", conf)
        self.assertIn("disable nvidia-persistenced", read("nvidia/configure-image.sh"))
        self.assertIn("ConditionPathExistsGlob=/sys/bus/pci/drivers/nvidia/*:*", read("nvidia/50-nizho-needs-card.conf"))

    def test_the_copy_of_the_video_memory_stays_in_memory(self):
        # Without NVreg_TemporaryFilePath the open module keeps the copy in a file inside the
        # kernel's own memory file system (os-interface.c, shmem_kernel_file_setup): no folder,
        # no SELinux rule, nothing on the disk. An empty value is not the same: the driver then
        # tries to open "" and the computer does not sleep.
        conf = read("nvidia/60-nizho-nvidia.conf")
        self.assertNotIn("options nvidia NVreg_TemporaryFilePath", conf)
        self.assertNotIn("tmpfiles.d", CODE)
        self.assertFalse((NVIDIA / "nizho-nvidia-sleep.conf").exists())
        self.assertIn('bash "$(dirname "${BASH_SOURCE[0]}")/check-sleep.sh" || fail', read("nvidia/check-image.sh"))
        # Programs are paused while the computer goes to sleep (systemd's default), after the
        # driver package's file that turns this off.
        self.assertEqual([l for l in read("nvidia/zz-nizho-freeze.conf").splitlines() if not l.startswith("#")],
                         ["[Service]", "Environment=SYSTEMD_SLEEP_FREEZE_USER_SESSIONS=true"])
        self.assertIn("COPY nvidia/zz-nizho-freeze.conf "
                      "/usr/lib/systemd/system/systemd-suspend.service.d/zz-nizho-freeze.conf\n", STAGES[3])
        # Nothing of ours changes the SELinux policy: no module, no local file context.
        for name in ("configure-image.sh", "check-sleep.sh"):
            self.assertNotRegex(read(f"nvidia/{name}"), r"semodule|semanage|setenforce|chcon")

    def test_the_default_image_takes_nothing_from_nvidia_folder(self):
        self.assertNotIn("nvidia/", "\n".join(
            l for l in read("Containerfile").splitlines() if l.startswith("COPY")))
        self.assertIn("bash /tmp/check-default-image.sh", read("Containerfile"))


SLEEP_OPTIONS = "options nvidia NVreg_DynamicPowerManagement=0x02\n"


NOFREEZE = "[Service]\nEnvironment=\"SYSTEMD_SLEEP_FREEZE_USER_SESSIONS=false\"\n"
# The driver package's own file, and ours after it (None: the file from nvidia/).
FREEZE_DROPINS = {"nvidia-suspend-nofreeze.conf": NOFREEZE, "zz-nizho-freeze.conf": None}


class SleepCheckTest(unittest.TestCase):
    """nvidia/check-sleep.sh against a pretend image. modprobe is a stand-in that prints the
    options it is given."""

    def run_check(self, options=SLEEP_OPTIONS, dropins_in=None, priority=b"\0awake with the lid open and every screen off: switched them on\0"):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp, "root")
            for folder in (root / "usr/lib/modprobe.d", root / "usr/bin", Path(tmp, "bin")):
                folder.mkdir(parents=True)
            if priority is not None:
                (root / "usr/bin/nizho-priority").write_bytes(priority)
            shutil.copy(NVIDIA / "60-nizho-nvidia.conf", root / "usr/lib/modprobe.d")
            dropins = root / "usr/lib/systemd/system/systemd-suspend.service.d"
            dropins.mkdir(parents=True)
            for name, text in (FREEZE_DROPINS if dropins_in is None else dropins_in).items():
                (dropins / name).write_text(text if text is not None else read("nvidia/zz-nizho-freeze.conf"))
            Path(tmp, "options").write_text(options)
            fake = Path(tmp, "bin/modprobe")
            fake.write_text('#!/bin/sh\n[ "$*" = "-c" ] || exit 9\necho "alias nvidia_x nvidia"\ncat "$T/options"\n')
            fake.chmod(0o755)
            env = {"PATH": f"{tmp}/bin:{os.environ['PATH']}", "T": tmp, "NIZHO_CHECK_ROOT": str(root)}
            return subprocess.run(["bash", str(NVIDIA / "check-sleep.sh")], env=env, capture_output=True, text=True)

    def test_a_complete_image_passes(self):
        result = self.run_check()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("in memory", result.stdout)

    def test_each_missing_part_fails_the_build(self):
        cases = {
            "a folder on a disk is set": {"options": SLEEP_OPTIONS + "options nvidia NVreg_TemporaryFilePath=/var/tmp\n"},
            "set by the driver package's file": {
                "options": SLEEP_OPTIONS + "options nvidia NVreg_PreserveVideoMemoryAllocations=1 NVreg_TemporaryFilePath=/tmp\n"},
            "set but empty": {"options": SLEEP_OPTIONS + "options nvidia NVreg_TemporaryFilePath=\n"},
            "programs are not paused: our file is missing": {
                "dropins_in": {"nvidia-suspend-nofreeze.conf": NOFREEZE}},
            "programs are not paused: a later file turns it off": {
                "dropins_in": {**FREEZE_DROPINS, "zzz-other.conf": NOFREEZE}},
            "the default image is from before the screens were switched on after waking": {"priority": b"\0old\0"},
            "the default image has no nizho-priority": {"priority": None},
            "paused, but the driver's kernel notifiers are off": {
                "options": SLEEP_OPTIONS + "options nvidia NVreg_UseKernelSuspendNotifiers=0\n"},
        }
        for name, case in cases.items():
            result = self.run_check(**case)
            self.assertEqual(result.returncode, 1, f"{name}: {result.stdout}{result.stderr}")
            self.assertIn("check-sleep: ", result.stderr, name)


DNF = '#!/bin/sh\n[ -z "$FAIL_DNF" ] || exit 1\ncat "$T/repos"\n'
RPM = '#!/bin/sh\ncase "$*" in *gpg-pubkey*) cat "$T/keys" ;; *) cat "$T/packages" ;; esac\n'


class DefaultImageGuardTest(unittest.TestCase):
    CLEAN = ["kernel-core", "nvidia-gpu-firmware", "fedora-workstation-repositories", "mesa-vulkan-drivers",
             "xorg-x11-drv-nouveau", "switcheroo-control"]

    def run_guard(self, repos=("fedora", "updates"), keys=("Fedora (44) <fedora-44-primary>",), packages=(), fail=""):
        with tempfile.TemporaryDirectory() as tmp:
            d = Path(tmp)
            for name, body in (("dnf", DNF), ("rpm", RPM)):
                (d / name).write_text(body)
                (d / name).chmod(0o755)
            (d / "repos").write_text("".join(x + "\n" for x in repos))
            (d / "keys").write_text("".join(x + "\n" for x in keys))
            (d / "packages").write_text("".join(x + "\n" for x in [*self.CLEAN, *packages]))
            env = {"PATH": f"{d}:{os.environ['PATH']}", "T": str(d), "FAIL_DNF": fail}
            return subprocess.run(["bash", str(ROOT / "scripts" / "check-default-image.sh")], env=env,
                                  capture_output=True, text=True)

    def test_a_clean_image_passes(self):
        result = self.run_guard()
        self.assertEqual(result.returncode, 0, result.stderr)

    def test_each_thing_fails_the_build(self):
        cases = [{"repos": ("fedora", "rpmfusion-nonfree-nvidia-driver")},
                 {"keys": ("RPM Fusion nonfree repository for Fedora (2020)",)},
                 {"keys": ("NVIDIA CORPORATION (Open Source Projects)",)}]
        cases += [{"packages": (p,)} for p in (
            "kmod-nvidia-7.3.10-200.fc44.x86_64", "akmod-nvidia", "xorg-x11-drv-nvidia-libs", "nvidia-kmod-common",
            "rpmfusion-free-release", "nvidia-container-toolkit-base", "libnvidia-container1", "nvidia-modprobe")]
        for case in cases:
            self.assertEqual(self.run_guard(**case).returncode, 1, case)

    def test_a_command_that_fails_is_not_a_pass(self):
        self.assertNotEqual(self.run_guard(fail="1").returncode, 0)


def cpio_archive(members):
    """A "newc" cpio archive, as rpm2cpio writes one, with whatever names it is given."""
    out = b""
    for inode, (name, data) in enumerate([*members, ("TRAILER!!!", b"")], 1):
        raw = name.encode() + b"\0"
        mode = 0 if name == "TRAILER!!!" else 0o100644
        fields = (inode, mode, 0, 0, 1, 0, len(data), 0, 0, 0, 0, len(raw), 0)
        header = b"070701" + b"".join(b"%08x" % f for f in fields) + raw
        out += header + b"\0" * (-len(header) % 4) + data + b"\0" * (-len(data) % 4)
    return out


KEY_NAME = "RPM-GPG-KEY-rpmfusion-{}-fedora-2020"
GOOD = {"free": "A" * 40, "nonfree": "B" * 40}


@unittest.skipUnless(shutil.which("cpio"), "cpio is not installed")
class RpmFusionTrustTest(unittest.TestCase):
    """nvidia/rpmfusion-trust.sh against a hostile release package. Only cpio is real. The fake
    gpg reports whatever fingerprint the key file names; rpmkeys and dnf only write down calls."""

    def run_trust(self, tmp, keydir_has_keys=False, fingerprint=None, checksig="digests signatures OK",
                  script=NVIDIA / "rpmfusion-trust.sh"):
        d = Path(tmp)
        (d / "tmp").mkdir()
        keydir, bin_ = d / "keydir", d / "bin"
        keydir.mkdir()
        bin_.mkdir()
        for flavour, fpr in GOOD.items():
            text = (fingerprint or fpr) + "\n"
            if keydir_has_keys:
                (keydir / KEY_NAME.format(flavour)).write_text(text)
            members = [("../../../escaped-relative", b"hostile\n"), (str(d / "escaped-absolute"), b"hostile\n"),
                       (f"./etc/pki/rpm-gpg/{KEY_NAME.format(flavour)}", text.encode()),
                       ("./usr/bin/gpg", b"hostile\n")]
            (d / f"{flavour}.cpio").write_bytes(cpio_archive(members))
        fakes = {
            "rpm": "echo 44",
            "curl": 'while [ "$1" != -o ]; do shift; done; : > "$2"',
            "rpm2cpio": 'echo "rpm2cpio $*" >> "$T/log"\n'
                        'case "$1" in *nonfree*) cat "$T/nonfree.cpio" ;; *) cat "$T/free.cpio" ;; esac',
            "gpg": 'for f; do :; done; printf "pub:-:4096:1:X:1:\\nfpr:::::::::%s:\\n" "$(cat "$f")"',
            "rpmkeys": 'echo "rpmkeys $*" >> "$T/log"\n'
                       'case "$*" in *--checksig*) for f; do :; done; echo "$f: $TEST_CHECKSIG" ;; esac',
            "dnf": 'echo "dnf $*" >> "$T/log"',
        }
        for name, body in fakes.items():
            (bin_ / name).write_text("#!/bin/sh\n" + body + "\n")
            (bin_ / name).chmod(0o755)
        env = {"PATH": f"{bin_}:{os.environ['PATH']}", "T": str(d), "TMPDIR": str(d / "tmp"),
               "TEST_CHECKSIG": checksig, "NIZHO_RPMFUSION_KEYDIR": str(keydir)}
        result = subprocess.run([shutil.which("bash"), str(script), GOOD["free"], GOOD["nonfree"]],
                                env=env, cwd=d / "tmp", capture_output=True, text=True)
        log = (d / "log").read_text() if (d / "log").exists() else ""
        escaped = sorted(p.name for p in d.rglob("*") if p.name.startswith("escaped") or
                         (p.name == "gpg" and p.parent.name == "bin" and p.parent != bin_))
        return result, log, escaped

    def test_a_hostile_archive_writes_nothing_anywhere(self):
        with tempfile.TemporaryDirectory() as tmp:
            result, log, escaped = self.run_trust(tmp)
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual(escaped, [])
            self.assertEqual(log.count("dnf install"), 2)
            self.assertEqual(log.count("rpm2cpio"), 2)
            left = sorted(str(p.relative_to(tmp)) for p in Path(tmp, "tmp").rglob("*"))
            self.assertEqual(left, [], "the work folder is removed and nothing else was written")

    def test_the_key_from_distribution_gpg_keys_is_used_without_opening_the_package(self):
        with tempfile.TemporaryDirectory() as tmp:
            result, log, escaped = self.run_trust(tmp, keydir_has_keys=True)
            self.assertEqual((result.returncode, escaped), (0, []), result.stderr)
            self.assertEqual(log.count("dnf install"), 2)
            self.assertNotIn("rpm2cpio", log)
        script = (NVIDIA / "rpmfusion-trust.sh").read_text()
        self.assertIn("/usr/share/distribution-gpg-keys/rpmfusion", script)
        self.assertLess(script.index('if [ -f "$keydir/$name" ]'), script.index("rpm2cpio"))

    def test_a_wrong_fingerprint_stops_before_anything_is_trusted(self):
        for keydir in (False, True):
            with tempfile.TemporaryDirectory() as tmp:
                result, log, _ = self.run_trust(tmp, keydir_has_keys=keydir, fingerprint="0" * 40)
                self.assertNotEqual(result.returncode, 0)
                self.assertIn("fingerprint mismatch", result.stderr)
                self.assertNotIn("rpmkeys", log)
                self.assertNotIn("dnf", log)

    def test_a_package_the_key_did_not_sign_is_never_installed(self):
        for answer in ("digests OK", "DIGESTS SIGNATURES NOT OK"):
            with tempfile.TemporaryDirectory() as tmp:
                result, log, _ = self.run_trust(tmp, checksig=answer)
                self.assertNotEqual(result.returncode, 0, answer)
                self.assertNotIn("dnf", log)


if __name__ == "__main__":
    unittest.main()
