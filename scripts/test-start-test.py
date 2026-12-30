#!/usr/bin/env python3
"""Test the start test itself (scripts/start-test/) with a made-up machine: what must stop an image does stop it.

    python3 -I scripts/test-start-test.py
"""
import datetime
import importlib.util
import json
import os
import re
import shutil
import struct
import subprocess
import sys
import tempfile
import unittest
import zlib
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.dont_write_bytecode = True
spec = importlib.util.spec_from_file_location("start_test", ROOT / "scripts/start-test/start_test.py")
st = importlib.util.module_from_spec(spec)
spec.loader.exec_module(st)

nv = st.next_version

OLD, NEW, OTHER = ("sha256:" + c * 64 for c in "abc")
IMAGE, TAG = "ghcr.io/nizho-os/nizho", "44.20270125.7"


def small_image():
    """(manifest, config, layer) of an image as our build makes them, with one tiny layer."""
    layer, inside = nv.one_file_layer(datetime.datetime(2027, 1, 25, tzinfo=datetime.timezone.utc))
    config = json.dumps({"architecture": "amd64", "os": "linux", "created": "2027-01-25T04:17:29Z",
                         "config": {"Labels": {"ostree.final-diffid": inside}},
                         "rootfs": {"type": "layers", "diff_ids": [inside]}, "history": [{"comment": "x"}]}).encode()
    manifest = json.dumps({"schemaVersion": 2, "annotations": {"ostree.final-diffid": inside},
                           "config": {"mediaType": nv.CONFIG, "digest": nv.digest_of(config), "size": len(config)},
                           "layers": [{"mediaType": nv.LAYER, "digest": nv.digest_of(layer), "size": len(layer)}]}).encode()
    return manifest, config, layer


class FakeNext:
    """The version after the new one, without a registry."""
    digest, key = "sha256:" + "d" * 64, "NEXT KEY"

    def offer(self):
        return {"/etc/containers/registries.conf.d/start-test.conf": "next"}


def png(path, bar=True, dock=True, launcher=False, black=False):
    """A picture as qmp.py writes it: no filters, three bytes a pixel. A soft wallpaper, stripes for bar and dock."""
    w, h = 320, 200

    def line(y):
        stripes = b"".join(bytes([250 if x // 4 % 2 else 20] * 3) for x in range(w))
        soft = b"".join(bytes([x // 4 + 30, y // 2 + 40, 60]) for x in range(w))
        if black:
            return bytes(3 * w)
        if bar and y < 8:
            return stripes
        if dock and y > 182:
            return soft[:240] + stripes[240:720] + soft[720:]
        return stripes[:400] + soft[400:] if launcher and 8 <= y < 110 else soft
    raw = b"".join(b"\0" + line(y) for y in range(h))

    def chunk(kind, data):
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))
    Path(path).write_bytes(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0))
                           + chunk(b"IDAT", zlib.compress(raw)) + chunk(b"IEND", b""))


class FakeMachine:
    """A computer with two versions. `new` and `old` name what is broken in each."""

    def __init__(self, out, new=(), old=(), now=0):
        self.out, self.broken, self.now = out, {NEW: set(new), OLD: set(old)}, now
        self.booted, self.staged, self.rollback = OLD, None, None
        self.boot = 0
        self.since = 0.0
        self.session = self.account = self.test_key = self.file = self.offered = self.launcher = False
        self.keys, self.last_stamp = {}, False
        self.password, self.commands, self.shots, self.starts_of_new = None, [], 0, 0

    # the clock the test uses
    def clock(self):
        return self.now

    def sleep(self, seconds):
        self.now += seconds
        # A version without a login screen: greenboot restarts it, and goes back after three starts.
        if self.booted == NEW and "login" in self.broken[NEW] and self.now - self.since > 150:
            self.starts_of_new += 1
            if self.starts_of_new >= 3:
                self.booted, self.rollback = OLD, NEW
            self.reboot()

    def reboot(self):
        self.boot += 1
        self.since, self.session, self.launcher = self.now, False, False

    def start(self):
        self.reboot()

    def has(self, fault):
        return fault in self.broken.get(self.booted, ())

    def facts(self):
        up = self.now - self.since
        lines = [f"boot_id=boot{self.boot}"]
        for unit in ("sddm", "nizhod", "firewalld"):
            bad = self.has({"sddm": "login"}.get(unit, unit))
            restarts = int(up // 5) if self.has(unit + "-loops") else 0
            lines += [f"{unit}.ActiveState={'failed' if bad else 'active'}", f"{unit}.NRestarts={restarts}"]
        ran = up > 40 and not self.has("greenboot-hangs")
        lines += [f"greenboot-healthcheck.ActiveState={'active' if ran else 'activating'}",
                  f"greenboot-healthcheck.Result={'exit-code' if self.has('greenboot') else 'success'}",
                  f"greenboot-healthcheck.ExecMainStatus={1 if self.has('greenboot') else 0}",
                  f"greenboot-healthcheck.ExecMainStartTimestampMonotonic={123 if ran else 0}"]
        for fault in self.broken.get(self.booted, ()):
            if fault.endswith(".service"):
                lines.append("failed=" + fault)
        lines.append("greeter=" + ("900" if self.account and not self.session and not self.has("login") else ""))
        dock = "" if self.has("dock") else str(1300 + (int(up // 5) if self.has("dock-loops") else 0))
        for name, pid in (("kwin_wayland", "1100"), ("plasmashell", "1200"), ("dock", dock)):
            lines.append(f"pid.{name}=" + (pid if self.session else ""))
        lines += ["name.dock=nizho-ribbon-dock", "new_account.dock=" + ("" if self.has("no-choice") else "ribbon")]
        lines += ["timer.ActiveState=" + ("inactive" if self.has("timer") else "active"),
                  "timer.SubState=" + ("dead" if self.has("timer") else "elapsed" if self.has("timer-ended") else "waiting")]
        for name, (good, _) in st.PRIVACY.items():
            lines.append(f"nizhod.{name}=" + ("" if self.has("nizhod") else "false" if self.has(name) else good))
        lines.append("signature_rule=" + ("no" if self.has("rule") else "yes"))
        return "\n".join(lines)

    def run(self, command, data="", limit=60):
        self.commands.append(command)
        self.now += 1
        if self.has("dead") or (self.has("dies") and self.session):
            return 255, "", ""
        if command.startswith("bash -s"):
            return 0, self.facts(), ""
        if command.startswith("cat /proc/sys"):
            return 0, f"boot{self.boot}\n", ""
        if command == "bootc status --json":
            image = lambda d: {"image": {"imageDigest": d}} if d else None
            return 0, json.dumps({"status": {"booted": image(self.booted), "staged": image(self.staged),
                                             "rollback": image(self.rollback)}}), ""
        if "nizho-oobe-apply" in command:
            self.account, self.password = True, data.strip()
        elif command.startswith("echo kept"):
            self.file = True
        elif command.startswith("bootc switch"):
            if self.has("no-network"):
                return 1, "", "error: connection timed out"
            if self.signed_by_test_key and not self.test_key and not self.has("rule"):
                return 1, "", "error: A signature was required, but no signature exists"
            self.staged = OTHER if self.has("moved-tag") else NEW
        elif command.startswith("python3 -I -c"):
            self.test_key = json.loads(data)
        elif command.startswith("cat > /etc/pki"):
            self.keys[command.split()[-1]] = data
        elif "cat > /etc/containers/registries" in command:
            self.offered = True
        elif f"systemctl start {st.UPDATER}.service" in command:
            return 0, self.update_service(), ""
        elif command == "systemctl reboot":
            if self.staged == FakeNext.digest and self.has("shutdown"):
                self.staged = None  # ostree's last step failed: the computer starts what it ran before
            if self.staged:
                self.booted, self.rollback, self.staged = self.staged, self.booted, None
            self.reboot()
        elif command == "bootc rollback":
            if not self.has("stays"):
                self.staged = self.rollback
        elif command.startswith("getent"):
            return (2 if self.has("names") else 0), "", ""
        elif command == st.CHECK:
            if self.has("upgrade"):
                return 1, "", "error"
            found = self.offered and self.next_is_trusted() and not self.has("finds-nothing")
            return 0, f"Update available\n  Digest: {FakeNext.digest}\n" if found else "No changes in: x\n", ""
        elif command.startswith("grep -qx kept"):
            return (1 if self.has("lost-file") or not self.file else 0), "", ""
        elif command.startswith("bootc status;"):
            return 0, f"log that holds {self.password}\n", ""
        return 0, "", ""

    def next_is_trusted(self):
        rule = (self.test_key or {}).get(f"{IMAGE}:{TAG}")
        return bool(rule) and self.keys.get(rule[0]["keyPath"]) == FakeNext.key

    def update_service(self):
        """What the test's command prints after a run of the update service."""
        def told(start, result, stamp, log=""):
            return f"start={start}\nResult={result}\n" + ("stamp=yes\n" if stamp else "") + "---\n" + log
        if self.has("updater"):
            return told(1, "exit-code", False, "nizho-upgrade: No such file or directory")
        if self.has("updater-skips"):
            return told(0, "exec-condition", False)
        if self.offered and not self.next_is_trusted() and not self.has("takes-anything"):
            why = "connection refused" if self.has("no-registry") else "invalid signature when validating ASN.1"
            return told(1, "exit-code", False, "error: " + why)
        if self.offered and not self.has("downloads-nothing"):
            self.staged = FakeNext.digest
        return told(0, "success", True)

    signed_by_test_key = False

    def shot(self, name):
        self.shots += 1
        path = self.out / f"{self.shots:02d}-{name}.png"
        png(path, bar=not self.has("no-bar"), dock=not self.has("undrawn-dock"), launcher=self.launcher,
            black=self.has("black" if self.session else "black-login"))
        return path

    def key(self, name):
        self.launcher = self.session and name == "meta_l" and not self.has("launcher")

    def type(self, text):
        if text == self.password and not self.has("sign-in"):
            self.session = True


class StartTest(unittest.TestCase):
    def go(self, new=(), old=(), test_key=None, signed_by_test_key=False):
        with tempfile.TemporaryDirectory() as tmp:
            out = Path(tmp)
            m = FakeMachine(out, new, old)
            m.signed_by_test_key = signed_by_test_key
            test = st.Test(m, out, IMAGE, TAG, NEW, OLD, FakeNext(), test_key, m.clock, m.sleep)
            passed = test.go()
            result = json.loads((out / "result.json").read_text())
            self.assertEqual(result["passed"], passed)
            for path in out.glob("*.*"):
                if path.suffix != ".png":
                    self.assertNotIn(m.password or "-none-", path.read_text())
            return passed, "\n".join(test.lines), result, m

    def refuses(self, words, **how):
        passed, lines, _, m = self.go(**how)
        self.assertFalse(passed, lines)
        self.assertIn(words, lines)
        return m

    def test_a_good_version_passes_and_reports_the_digest_the_machine_ran(self):
        passed, lines, result, m = self.go()
        self.assertTrue(passed, lines)
        self.assertEqual(result["digest"], NEW)
        self.assertEqual(m.booted, FakeNext.digest, "the test ends on the version after the new one")
        self.assertIn("own signature rule", lines)

    def test_a_broken_login_screen_stops_it(self):
        self.refuses("FAIL (new version)", new=["login"])

    def test_a_broken_dock_stops_it_although_all_services_run(self):
        self.refuses("the dock (nizho-ribbon-dock) is not running", new=["dock"])

    def test_other_faults_stop_it(self):
        for fault, words in {
                "nizhod": "the privacy service", "firewalld": "the firewall", "nizhod-loops": "keeps restarting",
                "dock-loops": "started again by itself", "greenboot": "greenboot) failed",
                "greenboot-hangs": "did not finish", "extra.service": "extra.service failed", "black": "screen is empty",
                "names": "no website name", "upgrade": "check for updates does not work", "rule": "must be signed is gone",
                "lost-file": "user's folder is gone", "sign-in": "signing in at the login screen",
                "black-login": "login screen is empty",
                "no-bar": "the top bar is not to be seen", "undrawn-dock": "the dock is not to be seen",
                "no-choice": "a new account would not start with the Ribbon Dock",
                "launcher": "the launcher does not open",
                "DnsStatus": "encrypted name lookup", "Firewall": "firewall's zone", "SandboxStatus": "browser's sandbox",
                "dead": "did not come up", "dies": "stopped answering", "stays": "after going back"}.items():
            with self.subTest(fault):
                self.refuses(words, new=[fault])

    def test_a_version_that_cannot_update_itself_stops_it(self):
        for fault, words in {
                "timer": "the timer that looks for updates is off", "timer-ended": "the timer that looks for updates is off",
                "updater": "it failed (exit-code): nizho-upgrade", "updater-skips": "it was skipped",
                "finds-nothing": "does not find the next version", "downloads-nothing": "not waiting for the restart",
                "shutdown": "downloaded, but the computer did not start it",
                "takes-anything": "signed with a key it does not know",
                "no-registry": "not because of the signature"}.items():
            with self.subTest(fault):
                self.refuses(words, new=[fault])

    def test_a_broken_updater_in_the_version_people_have_does_not_block_its_repair(self):
        for fault in ("timer", "updater", "Firewall", "black-login", "no-bar", "launcher"):
            self.assertTrue(self.go(old=[fault])[0], fault)

    def test_the_next_version_is_downloaded_and_started_after_going_back(self):
        passed, lines, _, m = self.go()
        self.assertTrue(passed, lines)
        self.assertEqual(sum(f"systemctl start {st.UPDATER}.service" in c for c in m.commands), 3)
        self.assertEqual(sum(c == "bootc rollback" for c in m.commands), 2)
        self.assertLess(lines.index("going back brings"), lines.index("runs that next version"))
        self.assertLess(lines.index("refuses a next version"), lines.index("the check finds the next version"))
        self.assertEqual(list(m.test_key), [f"{IMAGE}:{TAG}"], "the shipped rule stays as it is")

    def test_another_image_behind_the_name_stops_it(self):
        self.refuses("another image", old=["moved-tag"])

    def test_no_network_stops_it(self):
        self.refuses("did not accept the new version", old=["no-network"])

    def test_faults_of_the_version_people_have_do_not_block_its_repair(self):
        for old in (["dock"], ["no-choice"], ["extra.service"], ["black"], ["names"], ["sign-in"], ["login"]):
            with self.subTest(old):
                passed, lines, _, _ = self.go(old=old)
                self.assertTrue(passed, lines)
        self.assertIn("NOTE", lines)

    def test_a_fault_both_versions_have_in_a_side_service_does_not_block(self):
        self.assertTrue(self.go(new=["extra.service"], old=["extra.service"])[0])
        self.assertTrue(self.go(new=["crash@2-7.service"], old=["crash@1-3.service"])[0])

    def test_the_test_key_is_refused_first_and_then_only_added_for_one_tag(self):
        passed, lines, _, m = self.go(test_key="PUBLIC KEY", signed_by_test_key=True)
        self.assertTrue(passed, lines)
        self.assertEqual(list(m.test_key), [f"{IMAGE}:{TAG}"])
        self.assertEqual(m.keys["/etc/pki/containers/start-test.pub"], "PUBLIC KEY")
        self.assertIn("refused while", lines)

    def test_an_image_accepted_without_its_key_stops_it(self):
        self.refuses("accepted without that key", test_key="PUBLIC KEY", signed_by_test_key=True, old=["rule"])

    def test_a_network_fault_is_not_taken_for_a_refused_signature(self):
        self.refuses("not because of the signature", test_key="PUBLIC KEY", old=["no-network"])

    def test_no_facts_is_not_a_pass(self):
        self.assertTrue(st.judge({"failed": set()}, {"failed": set()}, set()))

    def test_the_facts_script_prints_what_the_judge_reads(self):
        script = (ROOT / "scripts/start-test/guest-facts.sh").read_text()
        code = (ROOT / "scripts/start-test/start_test.py").read_text()
        for name in ("sddm", "nizhod", "firewalld", "greenboot-healthcheck", *st.DESKTOP):
            self.assertIn(name, script)
        for name in ("Result", "NRestarts", "ExecMainStatus", "ActiveState", "ExecMainStartTimestampMonotonic"):
            self.assertIn("-p " + name, script)
            self.assertIn("." + name, code)
        for name in st.PRIVACY:
            self.assertIn(name, script)
        self.assertIn("new_account.dock=$(cat /etc/skel/.config/nizho/dock ", script)
        self.assertIn(st.UPDATER + ".timer", script)
        subprocess.run(["bash", "-n", str(ROOT / "scripts/start-test/guest-facts.sh")], check=True)

    def test_the_dock_it_looks_for_is_the_one_this_version_starts(self):
        script = (ROOT / "scripts/start-test/guest-facts.sh").read_text()
        part = script[script.index("dock=crystal-dock\n"):script.index("grub2-editenv")]
        with tempfile.TemporaryDirectory() as d:
            home, listed = Path(d, "home"), Path(d, "left-out.tsv")
            (home / ".config/nizho").mkdir(parents=True)
            part = part.replace("/usr/share/nizho/left-out.tsv", str(listed))
            for choice, out, dock in ((None, "", "crystal-dock"), ("classic", "", "crystal-dock"), ("ribbon", "", "nizho-ribbon-dock"),
                                      ("ribbon", "wheel\tx\ty\tz\n", "nizho-ribbon-dock"), ("ribbon", "ribbon-dock\tx\ty\tz\n", "crystal-dock")):
                if choice:
                    (home / ".config/nizho/dock").write_text(choice + "\n")
                listed.write_text(out)
                stand_ins = f'cat() {{ case $1 in /etc/skel/*) echo ribbon ;; *) command cat "$@" ;; esac; }}; user=x; getent() {{ echo "x:x:1:1::{home}:/bin/sh"; }}; pgrep() {{ echo "$4"; }}\n'
                said = subprocess.run(["bash", "-c", stand_ins + part], capture_output=True, text=True, check=True).stdout
                self.assertEqual(said, f"name.dock={dock}\nnew_account.dock=ribbon\npid.dock={dock[:15]} \n", (choice, out))

    def test_the_names_it_relies_on_are_those_in_the_image(self):
        gate = (ROOT / "system/nizho-update-gate").read_text()
        self.assertIn(st.STAMP, gate)
        dropin = ROOT / f"system/systemd/{st.UPDATER}.service.d/20-nizho-update-gate.conf"
        self.assertIn("nizho-update-gate stamp", dropin.read_text())
        self.assertIn(st.CHECK.split()[0], (ROOT / "Containerfile").read_text())
        daemon = (ROOT / "nizhod/src/ipc/interface.rs").read_text()
        for name in st.PRIVACY:
            self.assertIn("async fn " + re.sub("(?<!^)(?=[A-Z])", "_", name).lower() + "(", daemon)

    def test_wrong_arguments_are_refused(self):
        base = ["--disk", "d", "--image", "i", "--tag", "t", "--ovmf-code", "c", "--ovmf-vars", "v", "--out", "/nonexistent"]
        for extra in (["--digest", NEW, "--old-digest", NEW], ["--digest", "x", "--old-digest", OLD],
                      ["--digest", NEW, "--old-digest", OLD, "--tag", "t; reboot"]):
            done = subprocess.run([sys.executable, "-I", ROOT / "scripts/start-test/start_test.py", *base, *extra],
                                  capture_output=True)
            self.assertEqual(done.returncode, 2)

    def test_the_machine_keeps_the_shipped_firewall_and_asks_no_secret(self):
        code = (ROOT / "scripts/start-test/start_test.py").read_text()
        code += (ROOT / "scripts/start-test/next_version.py").read_text()
        self.assertNotRegex(code, re.compile("hostfwd|insecure-policy|insecureAccept|TOKEN|SIGNING"))
        self.assertNotIn('("0.0.0.0"', code)


class NextVersion(unittest.TestCase):
    """The version one step newer, and the registry that offers it."""

    def setUp(self):
        self.manifest, self.config, self.layer = small_image()
        self.next = nv.NextVersion(IMAGE, TAG, self.manifest, self.config)
        self.next.start()
        self.addCleanup(self.next.stop)
        self.tmp = Path(tempfile.mkdtemp())
        self.addCleanup(shutil.rmtree, self.tmp)

    def test_it_is_the_tested_image_and_one_small_layer(self):
        old, new = json.loads(self.manifest), json.loads(self.next.manifests[TAG])
        self.assertEqual(new["layers"][:-1], old["layers"])
        self.assertEqual(new["annotations"], old["annotations"])
        config = json.loads(self.next.blobs[new["config"]["digest"]])
        self.assertEqual(len(config["rootfs"]["diff_ids"]), 2)
        self.assertEqual(config["config"]["Labels"]["org.opencontainers.image.version"], TAG + ".next")
        self.assertGreater(config["created"], "2026-12")
        self.assertLess(new["layers"][-1]["size"], 2000)

    def test_it_only_gives_out_what_it_made(self):
        self.assertEqual(self.next.answer("/v2/")[0], 200)
        for path in ("/v2/next/manifests/latest", "/v2/next/blobs/" + nv.digest_of(self.layer), "/etc/passwd",
                     "/v2/next/blobs/../../etc/passwd"):
            self.assertEqual(self.next.answer(path)[0], 404, path)
        self.assertRaises(ValueError, nv.NextVersion, IMAGE, TAG, self.manifest, self.config + b" ")

    @unittest.skipUnless(shutil.which("skopeo"), "skopeo is not installed")
    def test_real_tools_follow_the_offer_and_check_the_signature(self):
        """skopeo reads registries and policy with the same library as bootc. No network: only our registry."""
        self.next.blobs[nv.digest_of(self.layer)] = self.layer
        for path, content in self.next.offer("127.0.0.1").items():
            file = self.tmp / Path(path).name
            file.write_text(content)
        (self.tmp / "d").mkdir()
        (self.tmp / "start-test.yaml").rename(self.tmp / "d/start-test.yaml")
        (self.tmp / "next.pub").write_text(self.next.key)
        # An older skopeo does not know CONTAINERS_REGISTRIES_CONF; every version reads the file in the home folder.
        home = self.tmp / ".config/containers"
        home.mkdir(parents=True)
        (self.tmp / "start-test.conf").rename(home / "registries.conf")

        def take(rules):
            (self.tmp / "policy.json").write_text(json.dumps({"default": [{"type": "reject"}],
                                                              "transports": {"docker": rules}}))
            shutil.rmtree(self.tmp / "got", ignore_errors=True)
            done = subprocess.run(["skopeo", "--policy", self.tmp / "policy.json", "--registries.d", self.tmp / "d", "copy",
                                   f"docker://{IMAGE}:{TAG}", f"dir:{self.tmp}/got"], capture_output=True, text=True,
                                  env={"PATH": os.environ["PATH"], "HOME": str(self.tmp), "XDG_RUNTIME_DIR": str(self.tmp)}, timeout=120)
            return done.returncode, done.stderr

        def rule(key):
            return [{"type": "sigstoreSigned", "keyPath": str(key), "signedIdentity": {"type": "matchRepository"}}]
        shipped = {IMAGE: rule(ROOT / "cosign.pub")}
        code, errors = take(shipped)
        self.assertNotEqual(code, 0)
        self.assertIn("signature", errors.lower())
        code, errors = take({**shipped, f"{IMAGE}:{TAG}": rule(self.tmp / "next.pub")})
        self.assertEqual(code, 0, errors)
        self.assertEqual(nv.digest_of((self.tmp / "got/manifest.json").read_bytes()), self.next.digest)


if __name__ == "__main__":
    sys.exit(unittest.main(verbosity=1))
