"""nizho gpu, run against fake commands, a fake sysfs and scripted answers.
Nothing here calls bootc, mokutil or systemctl, and nothing reads this computer's hardware."""
import contextlib
import hashlib
import importlib.machinery
import importlib.util
import io
import json
import os
import signal
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
loader = importlib.machinery.SourceFileLoader("nizho_gpu_under_test", os.path.join(HERE, "nizho-install"))
spec = importlib.util.spec_from_loader("nizho_gpu_under_test", loader)
nizho = importlib.util.module_from_spec(spec)
loader.exec_module(nizho)

BASE = "ghcr.io/nizho-os/nizho:latest"
NVIDIA = "ghcr.io/nizho-os/nizho-nvidia:latest"
CARD = (("0x10de", "0x030200", "none"),)
ON = "SecureBoot enabled\n"
PATCHED = ("run", "ask", "geteuid", "SYSFS", "CHECK_FILE", "CERT", "POLICY", "REGISTRIES_DIR", "STATUS_FILE",
           "BUILD_INFO", "CDI_FILE", "PROC_KEYS", "NVIDIA_CERT", "AUTH_FILES")
STOPS = (signal.SIGINT, signal.SIGTERM, signal.SIGHUP)


def sha(text):
    return hashlib.sha256(text.encode()).hexdigest()


def bootc_json(booted=BASE, staged=None):
    def slot(img):
        return {"image": {"image": {"image": img, "transport": "registry"}}} if img else None
    return json.dumps({"status": {"booted": slot(booted), "staged": slot(staged)}})


FOLDERS = []


def tearDownModule():
    for folder in FOLDERS:
        folder.cleanup()


class Harness:
    """A pretend computer. sb is what `mokutil --sb-state` prints; key is enrolled|waiting|missing|''.
    others: key requests of other programs that already wait (None: mokutil cannot list them).
    during_switch: called while `bootc switch` runs, to stop it; switch_stages: the switch is
    complete before that. As with the real mokutil, --import adds to the waiting list and
    --revoke-import empties all of it.
    image: what the registry says about the NVIDIA image before it is downloaded: "release" or
    "test" (its labels name that key, and the certificate image_cert), "unlabelled", or "missing"
    (not published, or no connection). during_revoke: called while the key request is cancelled."""

    def __init__(self, sb=ON, key="missing", booted=BASE, staged=None, gpus=CARD, root=True, answers=(),
                 import_rc=0, switch_rc=0, policy=True, layered=(), bootc_rc=0, cert=True, others=0,
                 during_switch=None, switch_stages=False, revoke_rc=0, during_import=None,
                 image="release", image_cert="certificate", during_revoke=None):
        self.image, self.image_cert, self.during_revoke = image, image_cert, during_revoke
        self.others, self.during_switch, self.switch_stages, self.revoke_rc = others, during_switch, switch_stages, revoke_rc
        self.during_import = during_import
        self.sb, self.key, self.booted, self.staged = sb, key, booted, staged
        self.root, self.import_rc, self.switch_rc, self.layered, self.bootc_rc = root, import_rc, switch_rc, layered, bootc_rc
        self.answers, self.questions, self.calls = list(answers), [], []
        self.outputs = {}
        self.tmp = tempfile.TemporaryDirectory(prefix="nizho-gpu-test-")
        FOLDERS.append(self.tmp)
        d = self.tmp.name
        self.paths = {name: os.path.join(d, name) for name in
                      ("cert", "policy", "status", "build", "cdi", "keys", "check", "nvidia-cert", "auth")}
        pci = os.path.join(d, "bus", "pci", "devices")
        os.makedirs(pci)
        for i, (vendor, cls, drv) in enumerate(gpus):
            dev = os.path.join(pci, f"0000:0{i}:00.0")
            os.makedirs(dev)
            self.write(os.path.join(dev, "vendor"), vendor + "\n")
            self.write(os.path.join(dev, "class"), cls + "\n")
            if drv != "none":
                os.symlink(os.path.join(d, "drivers", drv), os.path.join(dev, "driver"))
        if cert:
            self.write(self.paths["cert"], "certificate")
        self.reg_dir = os.path.join(d, "registries.d")
        os.makedirs(self.reg_dir)
        if policy:
            scope = {"ghcr.io/nizho-os/nizho-nvidia": [{"type": "sigstoreSigned", "keyPath": "/k"}]}
            self.write(self.paths["policy"], json.dumps({"transports": {"docker": scope}}))
            with open(os.path.join(HERE, "..", "system", "containers", "nizho.yaml")) as f:
                self.write(os.path.join(self.reg_dir, "nizho.yaml"), f.read())

    @staticmethod
    def write(path, text):
        os.makedirs(os.path.dirname(path), exist_ok=True)
        with open(path, "w") as f:
            f.write(text)

    def run(self, cmd, capture=False):
        self.calls.append(list(cmd))
        if cmd[:2] == ["mokutil", "--sb-state"]:
            return (0, self.sb) if self.sb else (127, "")
        if cmd[:2] == ["mokutil", "--test-key"]:
            # Exit statuses as in mokutil 0.7.2 (Fedora 44); the words are what count.
            return {"enrolled": (1, "cert is already enrolled\n"),
                    "waiting": (1, "cert is already in the enrollment request\n"),
                    "missing": (0, "cert is not enrolled\n")}.get(self.key, (127, ""))
        if cmd[:2] == ["mokutil", "--import"]:
            if self.during_import:
                self.during_import()
            if self.import_rc == 0 and self.key == "missing":
                self.key = "waiting"
            return self.import_rc, ""
        if cmd[:2] == ["mokutil", "--list-new"]:
            if self.others is None:
                return 1, ""
            count = self.others + (self.key == "waiting")
            return 0, "".join(f"[key {i + 1}]\nOwner: x\nSHA1 Fingerprint: 00\n\n" for i in range(count))
        if cmd[:2] == ["skopeo", "inspect"] and "--no-tags" in cmd:
            if self.image == "missing":
                return 1, ""
            labels = {"org.opencontainers.image.revision": "0" * 40}
            if self.image in ("release", "test"):
                labels.update({"org.nizho.module-key": self.image,
                               "org.nizho.module-cert-sha256": sha(self.image_cert)})
            return 0, json.dumps({"Name": "ghcr.io/nizho-os/nizho-nvidia", "Labels": labels})
        if cmd[:2] == ["mokutil", "--revoke-import"]:
            if self.during_revoke:
                self.during_revoke()
            if self.revoke_rc == 0:
                self.others = 0
                self.key = "missing" if self.key == "waiting" else self.key
            return self.revoke_rc, ""
        if cmd[:3] == ["bootc", "status", "--json"]:
            return self.bootc_rc, bootc_json(self.booted, self.staged) if self.bootc_rc == 0 else ""
        if cmd[:2] == ["bootc", "switch"]:
            if self.switch_stages:
                self.staged = cmd[2]
            if self.during_switch:
                self.during_switch()
            if self.switch_rc == 0:
                self.staged = cmd[2]
            return self.switch_rc, ""
        if cmd[:3] == ["rpm-ostree", "status", "--json"]:
            return 0, json.dumps({"deployments": [{"booted": True, "requested-packages": list(self.layered)}]})
        return self.outputs.get(tuple(cmd[:3]), (0, ""))

    def ask(self, question):
        self.questions.append(question)
        return self.answers.pop(0) if self.answers else False

    def go(self, *argv):
        saved = {name: getattr(nizho, name) for name in PATCHED}
        fakes = {"run": self.run, "ask": self.ask, "geteuid": lambda: 0 if self.root else 1000,
                 "SYSFS": self.tmp.name, "CHECK_FILE": self.paths["check"], "CERT": self.paths["cert"],
                 "POLICY": self.paths["policy"], "REGISTRIES_DIR": self.reg_dir,
                 "STATUS_FILE": self.paths["status"], "BUILD_INFO": self.paths["build"],
                 "CDI_FILE": self.paths["cdi"], "PROC_KEYS": self.paths["keys"],
                 "NVIDIA_CERT": self.paths["nvidia-cert"], "AUTH_FILES": (self.paths["auth"],)}
        handlers = {sig: signal.getsignal(sig) for sig in STOPS}
        for name, value in fakes.items():
            setattr(nizho, name, value)
        out, err, code = io.StringIO(), io.StringIO(), 0
        try:
            with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
                try:
                    nizho.cmd_gpu(list(argv))
                except SystemExit as e:
                    code = e.code if isinstance(e.code, int) else 1
        finally:
            # What the program left behind, then put back: after a stop it ignores further stops
            # until it ends, and this test process goes on.
            self.left = {sig: signal.getsignal(sig) for sig in STOPS}
            for sig, handler in handlers.items():
                signal.signal(sig, handler)
            for name, value in saved.items():
                setattr(nizho, name, value)
        return code, out.getvalue(), err.getvalue()

    def ran(self, *prefix):
        return [c for c in self.calls if c[:len(prefix)] == list(prefix)]

    def changes(self):
        """Every command that changes something, in the order it ran."""
        heads = (["bootc", "switch"], ["mokutil", "--import"], ["mokutil", "--delete"],
                 ["mokutil", "--revoke-import"], ["systemctl", "reboot"])
        return [c for c in self.calls if c[:2] in heads]


class Usage(unittest.TestCase):
    def test_on_and_off_need_root_and_run_nothing(self):
        for sub in ("on", "off"):
            h = Harness(root=False)
            code, _, err = h.go(sub, "--yes")
            self.assertNotEqual(code, 0)
            self.assertIn(f"sudo nizho gpu {sub}", err)
            self.assertEqual(h.calls, [])

    def test_unknown_words_are_usage(self):
        for argv in ((), ("enable",), ("on", "--force")):
            h = Harness()
            code, _, err = h.go(*argv)
            self.assertEqual(code, 2, argv)
            self.assertIn("usage: nizho gpu on|off|status", err)
            self.assertEqual(h.calls, [])

    def test_gpu_is_a_command(self):
        self.assertIs(nizho.COMMANDS["gpu"], nizho.cmd_gpu)


class TurnOn(unittest.TestCase):
    def test_secure_boot_off_refuses_and_changes_nothing(self):
        for sb in ("SecureBoot disabled\n", "SecureBoot enabled\nSecureBoot validation is disabled in shim\n",
                   "SecureBoot disabled\nPlatform is in Setup Mode\n"):
            h = Harness(sb=sb, answers=(True, True))
            code, _, err = h.go("on", "--yes")
            self.assertEqual(code, 1, sb)
            self.assertIn("Turn Secure Boot on in your computer's firmware settings first", err)
            self.assertIn("Nothing was changed", err)
            self.assertEqual((h.changes(), h.questions), ([], []), sb)

    def test_unknown_secure_boot_or_key_state_refuses(self):
        for kwargs in ({"sb": ""}, {"sb": "EFI variables are not supported on this system\n"}, {"key": ""}):
            h = Harness(**kwargs)
            code, _, _ = h.go("on", "--yes")
            self.assertEqual(code, 1, kwargs)
            self.assertEqual(h.changes(), [], kwargs)

    def test_no_nvidia_card_refuses_unless_any(self):
        amd = (("0x1002", "0x030000", "amdgpu"),)
        h = Harness(gpus=amd)
        code, _, err = h.go("on", "--yes")
        self.assertEqual(code, 1)
        self.assertIn("no NVIDIA graphics card", err)
        self.assertEqual(h.changes(), [])
        h = Harness(gpus=amd)
        self.assertEqual(h.go("on", "--yes", "--any")[0], 0)
        self.assertEqual(len(h.ran("bootc", "switch")), 1)

    def test_enrols_then_switches(self):
        h = Harness()
        code, out, err = h.go("on", "--yes")
        self.assertEqual(code, 0, err)
        self.assertEqual(h.changes(), [["mokutil", "--import", h.paths["cert"]], ["bootc", "switch", NVIDIA]])
        for words in ("It has not been tested on a computer with an NVIDIA card yet.",
                      "Nizho cannot inspect this code", "not the CUDA toolkit", "Enroll MOK",
                      "/usr/share/licenses/nizho-nvidia/LICENSE", "sudo nizho gpu off",
                      "a module\n    has full control of the computer. The key stays until you remove it.",
                      "Without internet: sudo bootc rollback, then restart.",
                      "set to\n  restart up to 3 times and then go back to the previous version (not tested with this driver\n  yet)"):
            self.assertIn(words, out)
        self.assertNotIn("after 3 failed starts", out)
        for word in ("secure ", "securely", "protected", "certified", "audited", "\u2014"):
            self.assertNotIn(word, out.lower().replace("secure boot", ""))

    def test_an_enrolled_or_waiting_key_is_not_imported_again(self):
        for key in ("enrolled", "waiting"):
            h = Harness(key=key)
            self.assertEqual(h.go("on", "--yes")[0], 0)
            self.assertEqual(h.changes(), [["bootc", "switch", NVIDIA]], key)

    def test_saying_no_or_having_no_terminal_changes_nothing(self):
        h = Harness(answers=(False,))
        code, out, _ = h.go("on")
        self.assertEqual(code, 3)
        self.assertIn("Nothing changed", out)
        self.assertEqual(h.changes(), [])

    def test_a_failed_import_stops_before_the_switch(self):
        h = Harness(import_rc=1)
        self.assertEqual(h.go("on", "--yes")[0], 1)
        self.assertEqual(h.ran("bootc", "switch"), [])

    def test_a_failed_switch_takes_back_only_our_own_enrolment(self):
        h = Harness(switch_rc=1)
        code, _, err = h.go("on", "--yes")
        self.assertEqual(code, 1)
        self.assertIn("may not be available", err)
        self.assertIn("The request to enrol Nizho's key was cancelled.", err)
        self.assertEqual(len(h.ran("mokutil", "--revoke-import")), 1)
        h = Harness(switch_rc=1, key="waiting")
        self.assertEqual(h.go("on", "--yes")[0], 1)
        self.assertEqual(h.ran("mokutil", "--revoke-import"), [])

    def test_a_failed_switch_never_drops_another_programs_waiting_key(self):
        # `mokutil --revoke-import` empties the whole waiting list, so it must not run here.
        for others, words in ((1, "Another key request was already waiting"), (3, "Another key request"),
                              (None, "Couldn't tell whether another key request is waiting")):
            h = Harness(switch_rc=1, others=others)
            code, _, err = h.go("on", "--yes")
            self.assertEqual(code, 1, others)
            self.assertEqual(h.ran("mokutil", "--revoke-import"), [], others)
            self.assertEqual((h.key, h.others), ("waiting", others))
            self.assertIn(words, err)
            self.assertIn("blue screen", err)
            self.assertIn("sudo mokutil --revoke-import", err)
            self.assertNotIn("was cancelled", err)

    def test_a_cancel_that_fails_is_said(self):
        h = Harness(switch_rc=1, revoke_rc=1)
        code, _, err = h.go("on", "--yes")
        self.assertEqual(code, 1)
        self.assertIn("could not be cancelled", err)
        self.assertNotIn("was cancelled", err)

    def test_ctrl_c_or_sigterm_during_the_switch_cancels_our_own_request_and_says_so(self):
        def ctrl_c():
            raise KeyboardInterrupt

        def sigterm():
            os.kill(os.getpid(), signal.SIGTERM)

        def sighup():   # the terminal was closed
            os.kill(os.getpid(), signal.SIGHUP)

        def real_ctrl_c():
            os.kill(os.getpid(), signal.SIGINT)

        for stop, status in ((ctrl_c, 130), (sigterm, 143), (sighup, 129), (real_ctrl_c, 130)):
            h = Harness(during_switch=stop)
            code, _, err = h.go("on", "--yes")
            self.assertEqual(code, status)
            self.assertEqual(h.changes(), [["mokutil", "--import", h.paths["cert"]], ["bootc", "switch", NVIDIA],
                                           ["mokutil", "--revoke-import"]])
            self.assertEqual(h.key, "missing")
            self.assertIn("stopped before the switch to the NVIDIA image was complete", err)
            self.assertIn("The request to enrol Nizho's key was cancelled.", err)
            self.assertNotIn("Traceback", err)
            self.assertEqual(set(h.left.values()), {signal.SIG_IGN}, "after a stop, further stops are ignored")
        # A run that was not stopped puts every handler back.
        h = Harness()
        before = {sig: signal.getsignal(sig) for sig in STOPS}
        self.assertEqual(h.go("on", "--yes")[0], 0)
        self.assertEqual(h.left, before)

    def test_a_second_stop_while_the_request_is_cancelled_does_not_cut_it_short(self):
        # Ctrl-C twice, or Ctrl-C and then the terminal closed: the taking back still finishes.
        def more_stops():
            for sig in STOPS:
                os.kill(os.getpid(), sig)

        for first in STOPS:
            h = Harness(during_switch=lambda first=first: os.kill(os.getpid(), first), during_revoke=more_stops)
            code, _, err = h.go("on", "--yes")
            self.assertEqual(code, 128 + first)
            self.assertEqual(h.ran("mokutil", "--revoke-import"), [["mokutil", "--revoke-import"]])
            self.assertEqual(h.key, "missing", "the request was cancelled")
            self.assertIn("The request to enrol Nizho's key was cancelled.", err)
            self.assertNotIn("Traceback", err)

    def test_an_image_that_cannot_be_reached_stops_before_a_key_is_asked_for(self):
        h = Harness(image="missing", answers=[True])
        code, out, err = h.go("on")
        self.assertEqual(code, 1)
        self.assertEqual((h.changes(), h.questions, out), ([], [], ""), "nothing asked, nothing changed")
        self.assertIn("can't be downloaded", err)
        self.assertIn("It may not be published yet, or there is no connection.", err)
        self.assertIn("no key was asked for", err)
        inspect = h.ran("skopeo", "inspect")
        self.assertEqual(inspect, [["skopeo", "inspect", "--no-tags", "docker://" + NVIDIA]])
        # With the login bootc uses, when there is one.
        h = Harness(key="enrolled")
        h.write(h.paths["auth"], "{}")
        self.assertEqual(h.go("on", "--yes")[0], 0)
        self.assertEqual(h.ran("skopeo", "inspect")[0][2:5], ["--no-tags", "--authfile", h.paths["auth"]])
        order = [h.calls.index(h.ran("skopeo", "inspect")[0]), h.calls.index(h.ran("bootc", "switch")[0])]
        self.assertEqual(order, sorted(order))

    def test_the_certificate_that_is_enrolled_follows_the_key_that_signed_the_image(self):
        # A test build is refused unless it was asked for, and an image signed with another key
        # or one that names no key is refused too: nothing is enrolled for them.
        for kwargs, words in (({"image": "test"}, "that image is a test build"),
                              ({"image_cert": "another certificate"}, "not signed with the key this computer would enrol"),
                              ({"image": "unlabelled"}, "the image doesn't say which key it uses")):
            h = Harness(**kwargs)
            code, out, err = h.go("on", "--yes")
            self.assertEqual((code, h.changes(), out), (1, [], ""), kwargs)
            self.assertIn(words, err)
            self.assertIn("Nothing was changed.", err)
        # Asked for with the hidden option: the TEST certificate is what gets enrolled, and it is said.
        h = Harness(image="test", image_cert="test certificate")
        test_cert = os.path.join(h.tmp.name, "nizho-kmod-test.der")
        h.write(test_cert, "test certificate")
        code, out, err = h.go("on", "--yes", "--tag", "candidate", "--test-key", test_cert)
        self.assertEqual(code, 0, err)
        self.assertEqual(h.changes(), [["mokutil", "--import", test_cert],
                                       ["bootc", "switch", "ghcr.io/nizho-os/nizho-nvidia:candidate"]])
        self.assertEqual(h.ran("mokutil", "--test-key"), [["mokutil", "--test-key", test_cert]])
        for words in ("THIS IS A TEST BUILD", "signed with Nizho's TEST key, not the release key",
                      "Use it only on\n  a test computer"):
            self.assertIn(words, out)
        # The option never turns a release image into a test, or the other way round.
        for kwargs in ({"image": "release"}, {"image": "test", "image_cert": "something else"}):
            h = Harness(**kwargs)
            h.write(test_cert, "test certificate")
            code, _, err = h.go("on", "--yes", "--test-key", test_cert)
            self.assertEqual((code, h.changes()), (1, []), kwargs)
        self.assertEqual(Harness().go("off", "--test-key", test_cert)[0], 2)
        self.assertNotIn("THIS IS A TEST BUILD", Harness().go("on", "--yes")[1])

    def test_on_a_running_nvidia_image_its_own_certificate_is_the_one_used(self):
        h = Harness(booted=NVIDIA, key="missing")
        h.write(h.paths["nvidia-cert"], "test certificate")
        self.assertEqual(h.go("on", "--yes")[0], 0)
        self.assertEqual(h.changes(), [["mokutil", "--import", h.paths["nvidia-cert"]]])
        h = Harness(booted=NVIDIA, key="enrolled", answers=[True, False])
        h.write(h.paths["nvidia-cert"], "test certificate")
        self.assertEqual(h.go("off", "--yes")[0], 0)
        self.assertEqual(h.changes(), [["bootc", "switch", BASE], ["mokutil", "--delete", h.paths["nvidia-cert"]]])

    def test_a_card_the_driver_does_not_support_is_refused(self):
        # GTX 1050 (1c8d) and MX150 (1d10) are older than the first supported card (1e02).
        for ids, refused in ((("1c8d",), True), (("1d10",), True), (("1e02",), False), (("28e0",), False),
                             (("1c8d", "2520"), False), (("",), False)):
            h = Harness(gpus=tuple(("0x10de", "0x030000", "none") for _ in ids), key="enrolled")
            for i, dev in enumerate(ids):
                if dev:
                    h.write(os.path.join(h.tmp.name, "bus", "pci", "devices", f"0000:0{i}:00.0", "device"), f"0x{dev}\n")
            code, out, err = h.go("on", "--yes")
            self.assertEqual(code, 1 if refused else 0, ids)
            if refused:
                self.assertEqual((h.changes(), h.questions, out), ([], [], ""))
                self.assertIn(f"10de:{ids[0]}", err)
                self.assertIn("is older than GTX 16 or RTX 20", err)
                self.assertIn("Nothing was changed.", err)
                self.assertEqual(h.go("on", "--yes", "--any")[0], 0, "--any overrides")

    def test_older_cards_are_named_before_the_question(self):
        h = Harness()
        _, out, _ = h.go("on")
        self.assertIn("Cards older than GTX 16 or RTX 20 do not work with this driver.", out)

    def test_a_stop_leaves_other_waiting_keys_and_says_what_is_left(self):
        def ctrl_c():
            raise KeyboardInterrupt
        h = Harness(during_switch=ctrl_c, others=1)
        code, _, err = h.go("on", "--yes")
        self.assertEqual(code, 130)
        self.assertEqual(h.ran("mokutil", "--revoke-import"), [])
        self.assertIn("both were left in place", err)
        self.assertIn("A blue screen (MOK management) will appear at the next start", err)
        # A key that was waiting before this run is not ours to cancel.
        h = Harness(during_switch=ctrl_c, key="waiting")
        code, _, err = h.go("on", "--yes")
        self.assertEqual((code, h.ran("mokutil", "--revoke-import"), h.key), (130, [], "waiting"))
        self.assertNotIn("cancelled", err)

    def test_a_stop_while_the_password_is_asked_changes_nothing(self):
        def ctrl_c():
            raise KeyboardInterrupt
        h = Harness(during_import=ctrl_c, import_rc=1)
        code, _, err = h.go("on", "--yes")
        self.assertEqual(code, 130)
        self.assertEqual(h.changes(), [["mokutil", "--import", h.paths["cert"]]])
        self.assertIn("The image this computer starts is unchanged.", err)

    def test_a_stop_after_the_switch_was_complete_keeps_the_key_request(self):
        def ctrl_c():
            raise KeyboardInterrupt
        h = Harness(during_switch=ctrl_c, switch_stages=True)
        code, _, err = h.go("on", "--yes")
        self.assertEqual(code, 130)
        self.assertEqual(h.ran("mokutil", "--revoke-import"), [])
        self.assertEqual(h.key, "waiting")
        self.assertIn("the NVIDIA image was already set for the next start", err)
        self.assertIn("finish the blue screen", err)
        self.assertIn("sudo nizho gpu off", err)

    def test_layered_packages_and_a_missing_policy_stop_it(self):
        for kwargs, words in (({"layered": ("htop",)}, "htop"), ({"policy": False}, "signature"),
                              ({"cert": False}, "certificate is missing"), ({"bootc_rc": 1}, "which image")):
            h = Harness(**kwargs)
            code, _, err = h.go("on", "--yes")
            self.assertEqual(code, 1, kwargs)
            self.assertIn(words, err)
            self.assertEqual(h.changes(), [], kwargs)

    def test_already_on_the_nvidia_image_only_enrols(self):
        h = Harness(booted=NVIDIA, key="missing", switch_rc=1)
        self.assertEqual(h.go("on", "--yes")[0], 0)
        self.assertEqual(h.changes(), [["mokutil", "--import", h.paths["cert"]]])
        h = Harness(staged=NVIDIA, key="enrolled")
        code, out, _ = h.go("on")
        self.assertEqual((code, h.changes()), (0, []))
        self.assertIn("Nothing changed", out)

    def test_after_off_without_a_restart_it_switches_again(self):
        h = Harness(booted=NVIDIA, staged=BASE, key="enrolled")
        self.assertEqual(h.go("on", "--yes")[0], 0)
        self.assertEqual(h.changes(), [["bootc", "switch", NVIDIA]])

    def test_the_hidden_tag_is_passed_on(self):
        h = Harness(key="enrolled")
        h.go("on", "--yes", "--tag", "candidate")
        self.assertEqual(h.ran("bootc", "switch"), [["bootc", "switch", "ghcr.io/nizho-os/nizho-nvidia:candidate"]])


class TurnOff(unittest.TestCase):
    def test_not_on_the_nvidia_image(self):
        h = Harness()
        code, out, _ = h.go("off", "--yes")
        self.assertEqual((code, h.changes()), (0, []))
        self.assertIn("isn't on the NVIDIA image", out)

    def test_switches_back_and_keeps_the_key_unless_asked(self):
        h = Harness(booted=NVIDIA, key="enrolled")
        code, out, _ = h.go("off", "--yes")
        self.assertEqual(code, 0)
        self.assertEqual(h.changes(), [["bootc", "switch", BASE]])
        self.assertIn("still enrolled", out)
        self.assertIn("a module has full control of the computer", out)
        h = Harness(booted=NVIDIA, key="enrolled", answers=(True, True, False))
        h.go("off")
        self.assertEqual(h.changes(), [["bootc", "switch", BASE], ["mokutil", "--delete", h.paths["cert"]]])

    def test_a_waiting_enrolment_is_cancelled(self):
        h = Harness(booted=BASE, staged=NVIDIA, key="waiting")
        code, out, _ = h.go("off", "--yes")
        self.assertEqual(code, 0)
        self.assertEqual(h.changes(), [["bootc", "switch", BASE], ["mokutil", "--revoke-import"]])
        self.assertIn("The request to enrol Nizho's key was cancelled.", out)

    def test_a_waiting_enrolment_is_left_when_another_key_waits_too(self):
        for others in (1, None):
            h = Harness(booted=BASE, staged=NVIDIA, key="waiting", others=others)
            code, out, _ = h.go("off", "--yes")
            self.assertEqual(code, 0)
            self.assertEqual(h.changes(), [["bootc", "switch", BASE]], others)
            self.assertIn("left in place", out)
            self.assertIn("sudo mokutil --revoke-import", out)

    def test_off_already_run_but_not_restarted_says_so(self):
        h = Harness(booted=NVIDIA, staged=BASE)
        code, out, _ = h.go("off", "--yes")
        self.assertEqual((code, h.changes()), (0, []))
        self.assertIn("The default image is already set for the next start.", out)
        self.assertNotIn("isn't on the NVIDIA image", out)
        h = Harness(booted=NVIDIA, staged="quay.io/example/other:1")
        _, out, _ = h.go("off", "--yes")
        self.assertIn("Another image is already set for the next start (quay.io/example/other:1)", out)
        self.assertEqual(h.changes(), [])

    def test_an_unreadable_key_state_is_said(self):
        h = Harness(booted=NVIDIA, key="")
        code, out, _ = h.go("off", "--yes")
        self.assertEqual(code, 0)
        self.assertIn("Couldn't tell whether Nizho's module key is still enrolled.", out)

    def test_a_stop_during_the_switch_back_touches_no_key(self):
        def ctrl_c():
            raise KeyboardInterrupt
        h = Harness(booted=NVIDIA, key="waiting", during_switch=ctrl_c)
        code, _, err = h.go("off", "--yes")
        self.assertEqual(code, 130)
        self.assertEqual(h.changes(), [["bootc", "switch", BASE]])
        self.assertIn("stopped before the switch back was complete", err)
        h = Harness(booted=NVIDIA, key="enrolled", during_switch=ctrl_c, switch_stages=True)
        code, _, err = h.go("off", "--yes")
        self.assertEqual(code, 130)
        self.assertIn("the default image was already set for the next start", err)

    def test_a_failed_switch_touches_no_key(self):
        h = Harness(booted=NVIDIA, key="waiting", switch_rc=1)
        self.assertEqual(h.go("off", "--yes")[0], 1)
        self.assertEqual(h.changes(), [["bootc", "switch", BASE]])


class Status(unittest.TestCase):
    def test_default_image_without_root_reads_the_start_up_copy(self):
        h = Harness(root=False, bootc_rc=1, sb="SecureBoot disabled\n")
        h.write(h.paths["status"], bootc_json(BASE))
        code, out, _ = h.go("status")
        self.assertEqual(code, 0)
        self.assertRegex(out, r"Booted image: +ghcr.io/nizho-os/nizho:latest")
        self.assertIn("off: the NVIDIA driver cannot load", out)
        self.assertRegex(out, r"NVIDIA driver: +not loaded")
        self.assertNotIn("Last start check", out)
        self.assertEqual(h.changes(), [])

    def test_without_lockdown_secure_boot_off_is_not_called_a_reason(self):
        h = Harness(sb="SecureBoot disabled\n")
        h.write(os.path.join(h.tmp.name, "kernel", "security", "lockdown"), "[none] integrity confidentiality\n")
        _, out, _ = h.go("status")
        self.assertRegex(out, r"Secure Boot: +off\n")

    def test_nvidia_image_reports_driver_containers_flatpak_and_lag(self):
        h = Harness(booted=NVIDIA, key="enrolled", gpus=(("0x10de", "0x030200", "nvidia"),))
        h.write(os.path.join(h.tmp.name, "module", "nvidia", "version"), "620.85.02\n")
        h.write(h.paths["cdi"], "cdiVersion: 0.5.0\n")
        h.write(h.paths["check"], "ok: the nvidia driver is running the NVIDIA graphics card\n")
        h.write(h.paths["keys"], "0001 I------ 1 perm asymmetri Nizho kernel module signing key: abc\n")
        h.write(h.paths["build"], json.dumps({"base": "ghcr.io/nizho-os/nizho@sha256:aaa"}))
        h.outputs[("skopeo", "inspect", "--format")] = (0, "sha256:bbb\n")
        h.outputs[("flatpak", "list", "--app")] = (0, "org.videolan.VLC\n")
        h.outputs[("flatpak", "list", "--runtime")] = (0, "org.freedesktop.Platform.GL.nvidia-620-85-02\n")
        code, out, err = h.go("status")
        self.assertEqual(code, 0, err)
        for pattern in (r"NVIDIA driver: +620\.85\.02", r"Running kernel: +has the module key",
                        r"Container \(CDI\): +device file written", r"Flatpak libraries: +missing",
                        r"NVIDIA image: +built on a different default image", r"Last start check: +ok:"):
            self.assertRegex(out, pattern)

    def test_a_test_build_says_that_it_is_one(self):
        h = Harness(booted=NVIDIA, key="enrolled")
        h.write(h.paths["nvidia-cert"], "test certificate")
        h.write(h.paths["build"], json.dumps({"base": "ghcr.io/nizho-os/nizho@sha256:aaa", "module_key": "test"}))
        h.write(h.paths["keys"], "0001 I------ 1 perm asymmetri Nizho TEST kernel module signing key: abc\n")
        out = h.go("status")[1]
        self.assertRegex(out, r"Build: +TEST BUILD: the kernel module is signed with Nizho's TEST key")
        self.assertRegex(out, r"Running kernel: +has the module key")
        self.assertEqual(h.ran("mokutil", "--test-key"), [["mokutil", "--test-key", h.paths["nvidia-cert"]]])
        h = Harness(booted=NVIDIA, key="enrolled")
        h.write(h.paths["build"], json.dumps({"base": "ghcr.io/nizho-os/nizho@sha256:aaa", "module_key": "release"}))
        self.assertNotIn("TEST", h.go("status")[1])

    def test_same_base_and_no_answer(self):
        h = Harness(booted=NVIDIA)
        h.write(h.paths["build"], json.dumps({"base": "ghcr.io/nizho-os/nizho@sha256:aaa"}))
        h.outputs[("skopeo", "inspect", "--format")] = (0, "sha256:aaa\n")
        self.assertIn("built on the latest default image", h.go("status")[1])
        h.outputs[("skopeo", "inspect", "--format")] = (1, "")
        self.assertIn("could not check", h.go("status")[1])


if __name__ == "__main__":
    unittest.main()
