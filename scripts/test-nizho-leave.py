#!/usr/bin/env python3
"""Test system/nizho-leave and system/leave/nizho-left with stand-ins, offline and unprivileged.

    python3 -I scripts/test-nizho-leave.py

The stand-ins for bootc, rpm-ostree, ostree, systemctl, gpg and restorecon write their argument lists to a log and answer
from a small state file. No real one is called, and nothing outside a temporary folder is written. The words of gpg and
of `ostree show` were taken from real runs against Fedora's server on 28 Dec 2026. That the move works on a computer
is not shown here: that needs a virtual machine.
"""
import json
import os
import re
import signal
import subprocess
import sys
import tempfile
import time
import unittest
from pathlib import Path

REPO = Path(__file__).resolve().parent.parent
SCRIPT = REPO / "system/nizho-leave"
LEAVE = REPO / "system/leave"
LEFT = LEAVE / "nizho-left"
KEY = "36F612DCF27F7D1A48A835E4DBFCF71C6D9F90A6"
MACHINE = os.uname().machine
BRANCH = f"fedora/44/{MACHINE}/kinoite"
COMMIT = "f5994d58c1f3ad93e42935c6bfa11a6a40a482efb9edada98c584789cb85fd2a"
GOOD = f"""commit {COMMIT}
Date:  2026-12-27 00:41:49 +0000
Version: 44.20261227.0
(no subject)

Found 1 signature:

  Signature made Sun Dec 27 06:13:56 2026 using RSA key ID DBFCF71C6D9F90A6
  Good signature from "Fedora <fedora-44-primary@fedoraproject.org>"
"""
NO_KEY = GOOD.replace('Good signature from "Fedora <fedora-44-primary@fedoraproject.org>"', "Can't check signature: public key not found")
OTHER_KEY = GOOD.replace("DBFCF71C6D9F90A6", "829B606631645531").replace("44-primary", "43-primary")
SHOWN = f"""pub:-:4096:1:DBFCF71C6D9F90A6:1736879931:::-:::escESC::::::23::0:
fpr:::::::::{KEY}:
uid:-::::1736879931::562CE2BA065730B086982FA62864934F74BCBEAA::Fedora (44) <fedora-44-primary@fedoraproject.org>::::::::::0:
"""
FAKE = f"#!{sys.executable} -I" + r"""
import json, os, signal, sys, time
here = os.environ["FAKE_DIR"]
name, args = os.path.basename(sys.argv[0]), sys.argv[1:]
line = " ".join([name, *args])
with open(here + "/log", "a") as f:
    f.write(line + "\n")
path = here + "/state.json"
s = json.load(open(path))
def save():
    json.dump(s, open(path, "w"))
if any(line.startswith(bad) for bad in s["fails"]):
    sys.exit(1)
if name == "bootc":
    print(json.dumps(s["bootc"]))
elif name == "gpg":
    print(s["gpg"], end="")
elif name == "systemctl" and args[0] == "is-active":
    print(s["active"].get(args[-1], "inactive"))
    sys.exit(0 if s["active"].get(args[-1]) == "active" else 3)
elif name == "systemctl" and args[0] == "is-enabled":
    sys.exit(0 if args[-1] in s["enabled"] else 1)
elif name == "ostree" and args[:2] == ["admin", "config-diff"]:
    print(s["diff"], end="")
elif name == "ostree" and args[:2] == ["admin", "pin"]:
    s["deployments"][-1]["pinned"] = "--unpin" not in args
    save()
elif name == "ostree" and args[0] == "show":
    print(s["show"], end="")
elif name == "rpm-ostree" and args[0] == "status":
    print(json.dumps({"deployments": s["deployments"]}))
elif name == "rpm-ostree" and args[0] == "rebase":
    if s.get("spoil"):
        os.unlink(s["spoil"])
        os.makedirs(s["spoil"] + "/in-the-way")
    if s.get("hang"):
        open(here + "/hangs", "w").close()
        time.sleep(30)
    s["deployments"].insert(0, dict({"staged": True, "booted": False, "origin": args[1], "checksum": s["commit"], "version": "44.20261227.0"}, **s["waiting"]))
    if s.get("unpins"):
        s["deployments"][-1]["pinned"] = False
    save()
elif name == "rpm-ostree" and args[0] == "cleanup":
    s["deployments"] = [d for d in s["deployments"] if not d.get("staged")]
    save()
"""


class World:
    """A computer with Nizho in a folder, and the stand-ins."""

    def __init__(self, folder):
        self.dir = Path(folder)
        self.root, self.bin = self.dir / "root", self.dir / "bin"
        self.bin.mkdir()
        for name in ("bootc", "rpm-ostree", "ostree", "systemctl", "gpg", "restorecon"):
            (self.bin / name).write_text(FAKE)
            (self.bin / name).chmod(0o755)
        self.put("usr/lib/nizho-release", "1.0-preview\n")
        self.put("usr/lib/os-release", 'NAME="Nizho"\nVERSION_ID=44\nSUPPORT_END=2027-05-19\n')
        for at in ("usr/etc", "etc"):
            self.put(f"{at}/pki/rpm-gpg/RPM-GPG-KEY-fedora-44-primary", "a key\n")
        for f in LEAVE.iterdir():
            if f.is_file():
                self.put(f"usr/share/nizho/leave/{f.name}", f.read_text())
        link = self.root / "etc/systemd/system-generators/systemd-gpt-auto-generator"
        link.parent.mkdir(parents=True)
        link.symlink_to("/dev/null")
        server = self.dir / "server/refs/heads" / BRANCH
        server.parent.mkdir(parents=True)
        server.write_text(COMMIT + "\n")
        (self.dir / "mirrorlist").write_text(f"file://{self.dir}/server\n")
        self.state = {
            "bootc": {"status": {"staged": None, "rollbackQueued": False, "booted": {"image": {"image": {"image": "ghcr.io/nizho-os/nizho:latest"}}}}},
            "deployments": [{"booted": True, "staged": False, "pinned": False, "checksum": "1" * 64, "requested-packages": []}],
            "active": {"bootc-fetch-apply-updates.timer": "active"}, "enabled": [], "fails": [], "waiting": {}, "commit": COMMIT,
            "diff": "M    fstab\nA    pki\nA    nizho/update-trust-1.done\n", "gpg": SHOWN, "show": GOOD}
        self.env = {"FAKE_DIR": str(self.dir), "NIZHO_LEAVE_TEST": "1", "NIZHO_LEAVE_ROOT": str(self.root), "NIZHO_LEAVE_BIN": str(self.bin),
                    "NIZHO_LEAVE_FREE": f"{40 << 30} {1 << 30}", "NIZHO_LEAVE_MIRRORS": f"file://{self.dir}/mirrorlist",
                    "NIZHO_LEAVE_TODAY": "2026-12-28", "PATH": "/usr/bin", "HOME": str(self.dir)}

    def put(self, path, text):
        f = self.root / path
        f.parent.mkdir(parents=True, exist_ok=True)
        f.write_text(text)

    def battery(self, **supplies):
        for name, words in supplies.items():
            for key, value in words.items():
                self.put(f"sys/class/power_supply/{name}/{key}", value + "\n")

    def files(self):
        """Everything below root: path -> contents, link or mode."""
        out = {}
        for p in sorted(self.root.rglob("*")):
            if p.is_symlink():
                out[str(p.relative_to(self.root))] = "-> " + os.readlink(p)
            elif p.is_file():
                out[str(p.relative_to(self.root))] = p.read_text()
        return out

    def start(self, *args):
        (self.dir / "state.json").write_text(json.dumps(self.state))
        (self.dir / "log").write_text("")
        return subprocess.Popen([sys.executable, "-I", str(SCRIPT), *args], env=self.env, text=True, stdin=subprocess.PIPE,
                                stdout=subprocess.PIPE, stderr=subprocess.PIPE)

    def run(self, *args, says="yes\n"):
        p = self.start(*args)
        self.out, self.err = p.communicate(says, timeout=60)
        self.code = p.returncode
        return self

    def log(self):
        return (self.dir / "log").read_text().splitlines()

    def now(self):
        return json.loads((self.dir / "state.json").read_text())


# What the program may run before the yes: nothing here changes anything.
READS = re.compile(r"bootc status|rpm-ostree status|ostree admin config-diff|systemctl is-(active|enabled)|gpg .*--show-keys")


class Case(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory(prefix="nizho-leave-test-")
        self.addCleanup(folder.cleanup)
        self.w = World(folder.name)
        self.first = self.w.files()

    def refused(self, words, *args):
        """It stops with these words, before the question, and nothing was changed."""
        w = self.w.run(*args)
        self.assertEqual(w.code, 1, w.out + w.err)
        self.assertIn(words, w.err)
        self.assertNotIn("type yes", w.out)
        self.only_read()

    def only_read(self):
        self.assertEqual([line for line in self.w.log() if not READS.match(line)], [])

    def as_before(self):
        """After a failure: the files, the pin and the timer are as they were, and nothing waits."""
        self.assertEqual(self.w.files(), self.first)
        self.assertEqual(self.w.now()["deployments"], self.w.state["deployments"])
        log = self.w.log()
        self.assertIn("systemctl unmask --runtime bootc-fetch-apply-updates.timer bootc-fetch-apply-updates.service", log)
        self.assertIn("systemctl start bootc-fetch-apply-updates.timer", log)

    def failed(self, words):
        w = self.w.run()
        self.assertEqual(w.code, 1, w.out + w.err)
        self.assertIn(words, w.err)
        self.assertNotIn("is ready", w.out)
        return w


class Before(Case):
    """The checks. Each one stops the move, and nothing is written before the yes."""

    def test_only_yes_is_a_yes(self):
        for says in ("", "\n", "y\n", "no\n", "Yes please\n", "yes, but later\n"):
            w = self.w.run(says=says)
            self.assertEqual(w.code, 1)
            self.assertIn("Nothing was changed.", w.out)
            self.only_read()
        self.assertEqual(self.w.files(), self.first)

    def test_check_asks_nothing_and_changes_nothing(self):
        w = self.w.run("--check")
        self.assertEqual(w.code, 0, w.err)
        self.assertNotIn("type yes", w.out)
        self.only_read()
        self.assertEqual(w.files(), self.first)

    def test_words_before_the_yes(self):
        out = self.w.run("--check").out
        for part in ("STAYS", "CHANGES", "LOST IN FEDORA", "THE WAY BACK", "backup", "recovery key", KEY,
                     "not been tried on a computer yet, and not in a virtual machine either",
                     "Whether the PIN works in Fedora has not been tried",
                     "sudo rpm-ostree rollback", "start menu", "account password"):
            self.assertIn(part, " ".join(out.split()))
        self.assertIn("own: 2.", out)       # the changed files in /etc, without the folder
        self.assertNotRegex(out.lower(), r"\bsecure\b|\bsafe\b|protected|100 ?%|anonymous|guarantee")

    def test_no_promise_about_the_pin(self):
        out = self.w.run("--check").out
        self.assertNotIn("PIN should", out)
        self.assertIn("password or the recovery key", " ".join(out.split()))

    def test_the_firefox_line_fills_the_folder_firefox_reads(self):
        line = next(l.strip() for l in self.w.run("--check").out.splitlines() if l.strip().startswith("cp "))
        for there in (False, True):
            home = self.w.dir / f"home-{there}"
            (home / ".local/share/nizho/firefox-profile/abc.default").mkdir(parents=True)
            (home / ".local/share/nizho/firefox-profile/profiles.ini").write_text("mine\n")
            if there:
                (home / ".mozilla").mkdir()
            subprocess.run(["/bin/sh", "-c", line], env={"HOME": str(home), "PATH": "/usr/bin"}, check=True)
            self.assertEqual((home / ".mozilla/profiles.ini").read_text(), "mine\n", there)
            self.assertFalse((home / ".mozilla/firefox-profile").exists(), there)

    def test_other_words_do_nothing(self):
        w = self.w.run("--now")
        self.assertEqual((w.code, w.log()), (2, []))

    def test_not_nizho(self):
        (self.w.root / "usr/lib/nizho-release").unlink()
        self.refused("does not run Nizho")

    def test_other_image(self):
        for image in ("ghcr.io/other/nizho:latest", "ghcr.io/nizho-os/nizhoweb:latest", "localhost/nizho:dev"):
            self.w.state["bootc"]["status"]["booted"]["image"]["image"]["image"] = image
            self.refused("not Nizho's own image")

    def test_status_cannot_be_read(self):
        self.w.state["fails"] = ["bootc status"]
        self.refused("Could not read which system is running")

    def test_a_version_waits(self):
        self.w.state["bootc"]["status"]["staged"] = {"image": {}}
        self.refused("waits for a restart")
        self.w.state["bootc"]["status"].update(staged=None, rollbackQueued=True)
        self.refused("waits for a restart")

    def test_an_update_is_running(self):
        for word in ("active", "activating"):
            self.w.state["active"]["bootc-fetch-apply-updates.service"] = word
            self.refused("being downloaded right now")

    def test_added_packages(self):
        for key in ("requested-packages", "requested-local-packages", "requested-base-removals"):
            self.w.state["deployments"] = [{"booted": True, key: ["htop"]}]
            self.refused("htop")
        self.w.state["deployments"] = []
        self.refused("whether packages were added")

    def test_a_third_version_that_is_kept(self):
        self.w.state["deployments"].append({"booted": False, "pinned": True, "checksum": "2" * 64})
        self.refused("kept on the disk on purpose")

    def test_changed_login_screen(self):
        for name in ("display-manager.service", "default.target"):
            self.w.state["diff"] = f"M    systemd/system/{name}\n"
            self.refused(name)
        self.w.state["fails"] = ["ostree admin config-diff"]
        self.refused("which settings in /etc")

    def test_remote_login(self):
        for unit in ("sshd.service", "sshd.socket"):
            self.w.state["enabled"] = [unit]
            self.refused("Remote login is on")

    def test_battery(self):
        self.w.battery(BAT0={"type": "Battery", "capacity": "49"}, AC={"type": "Mains", "online": "0"})
        self.refused("battery is below 50 %")
        self.w.battery(AC={"online": "1"})
        self.assertEqual(self.w.run("--check").code, 0)
        self.w.battery(AC={"online": "0"}, BAT0={"capacity": "50"})
        self.assertEqual(self.w.run("--check").code, 0)
        self.w.battery(MOUSE={"type": "Battery", "scope": "Device", "capacity": "3"})
        self.assertEqual(self.w.run("--check").code, 0)

    def test_room(self):
        self.w.env["NIZHO_LEAVE_FREE"] = f"{11 << 30} {1 << 30}"
        self.refused("Too little room on the system disk")
        self.w.env["NIZHO_LEAVE_FREE"] = f"{40 << 30} {300 << 20}"
        self.refused("Too little room on the start partition")

    def test_key(self):
        said = "The key of Fedora 44"
        self.w.put("etc/pki/rpm-gpg/RPM-GPG-KEY-fedora-44-primary", "another key\n")
        self.refused(said)
        self.w.put("etc/pki/rpm-gpg/RPM-GPG-KEY-fedora-44-primary", "a key\n")
        for shown in ("", SHOWN + SHOWN, SHOWN + SHOWN.split("uid:")[0], SHOWN.replace("44-primary", "43-primary"), SHOWN.replace("fedoraproject.org", "example.org")):
            self.w.state["gpg"] = shown
            self.refused(said)
        self.w.state["gpg"] = SHOWN
        (self.w.root / "usr/etc/pki/rpm-gpg/RPM-GPG-KEY-fedora-44-primary").unlink()
        self.refused(said)

    def test_a_source_that_is_not_fedoras(self):
        real = (LEAVE / "fedora.conf").read_text()
        for text in (real.replace("gpg-verify=true", "gpg-verify=false"), real.replace("ostree.fedoraproject.org\n", "example.org\n", 1)):
            self.assertNotEqual(text, real)
            self.w.put("etc/ostree/remotes.d/fedora.conf", text)
            self.refused("not as Fedora ships it")
        self.w.put("etc/ostree/remotes.d/fedora.conf", real)
        self.assertEqual(self.w.run("--check").code, 0)
        self.w.put("etc/ostree/remotes.d/more.conf", real)
        self.refused("not as Fedora ships it")

    def test_fedora_is_not_there(self):
        (self.w.dir / "server/refs/heads" / BRANCH).write_text("<html>a sign-in page</html>")
        self.refused("could not be reached")
        (self.w.dir / "server/refs/heads" / BRANCH).unlink()
        self.refused("could not be reached")

    def test_a_fedora_that_ended_is_said(self):
        self.assertNotIn("no updates any more", self.w.run("--check").out)
        self.w.env["NIZHO_LEAVE_TODAY"] = "2027-05-20"
        self.assertIn("gets no updates any more since 2027-05-19", self.w.run("--check").out)

    def test_the_hooks_need_the_test_word(self):
        del self.w.env["NIZHO_LEAVE_TEST"]
        w = self.w.run()
        self.assertEqual((w.code, w.log()), (1, []))
        self.assertIn("administrator", w.err)


class Move(Case):
    """After the yes."""

    def test_ready(self):
        w = self.w.run()
        self.assertEqual(w.code, 0, w.err)
        for part in ("Fedora 44.20261227.0 is ready", "next restart", "sudo rpm-ostree cleanup --pending", "sudo rpm-ostree rollback"):
            self.assertIn(part, w.out)
        log = [line for line in w.log() if not READS.match(line)]
        order = ["systemctl mask --runtime --now bootc-fetch-apply-updates.timer bootc-fetch-apply-updates.service", "ostree admin pin booted",
                 "restorecon -F ", f"rpm-ostree rebase fedora:{BRANCH}", f"ostree show --gpg-verify-remote=fedora {COMMIT}"]
        self.assertEqual(len(log), len(order), log)
        for line, want in zip(log, order):
            self.assertTrue(line.startswith(want), (line, want))
        self.assertTrue(w.now()["deployments"][-1]["pinned"])
        # Changing one's mind takes back the kept version too, or it stays on the disk for good.
        said = " ".join(w.out.split())
        self.assertIn("sudo rpm-ostree cleanup --pending && sudo ostree admin pin --unpin booted", said)
        self.assertIn("then restart", said)
        self.assertIn("3. ", w.out.split("THE WAY BACK")[-1])

    def test_the_nvidia_image(self):
        self.assertNotIn("NVIDIA", self.w.run().out)
        self.assertNotIn("kargs", " ".join(self.w.log()))
        self.w.state["bootc"]["status"]["booted"]["image"]["image"]["image"] = "ghcr.io/nizho-os/nizho-nvidia:latest"
        w = self.w.run()
        self.assertEqual(w.code, 0, w.err)
        self.assertIn("NVIDIA's own driver and CUDA", w.out)
        log = w.log()
        at = next(i for i, line in enumerate(log) if line.startswith("rpm-ostree kargs "))
        self.assertIn("--delete-if-present=modprobe.blacklist=nouveau,nova_core", log[at])
        self.assertLess(log.index(f"rpm-ostree rebase fedora:{BRANCH}"), at)
        self.assertGreater(next(i for i, line in enumerate(log) if line.startswith("ostree show")), at)
        self.w.state["fails"] = ["rpm-ostree kargs"]
        self.failed("could not be taken out")
        self.assertIn("rpm-ostree cleanup --pending", self.w.log())

    def test_nothing_turns_a_check_off(self):
        w = self.w.run()
        self.assertNotRegex(" ".join(w.log()), r"insecure|unverified|no-gpg|--force|quay|docker|policy")
        text = (w.root / "etc/ostree/remotes.d/fedora.conf").read_text()
        self.assertIn("gpg-verify=true", text)
        self.assertEqual([p for p in w.files() if "containers" in p], [])

    def test_what_goes_along(self):
        files = self.w.run().files()
        new = {p for p in files if self.first.get(p) != files[p]}
        self.assertEqual(new, {"etc/ostree/remotes.d/fedora.conf", "etc/nizho/leave/nizho-left", "etc/systemd/system/nizho-left.service",
                               "etc/systemd/system/multi-user.target.wants/nizho-left.service", "etc/xdg/plasma-workspace/env/nizho-left.sh",
                               "etc/systemd/system-generators/systemd-gpt-auto-generator"})
        # ostree takes a link along only when its text differs from the image's; it must still mean /dev/null.
        link = "etc/systemd/system-generators/systemd-gpt-auto-generator"
        goal = files[link][3:]
        self.assertNotEqual(goal, "/dev/null")
        self.assertEqual(os.path.normpath("/" + os.path.dirname(link) + "/" + goal), "/dev/null")
        # Every file must have its label before it goes along.
        labelled = next(line for line in self.w.log() if line.startswith("restorecon"))
        for path in new:
            self.assertIn(str(self.w.root / path), labelled)

    def test_wrong_signature(self):
        for show in (NO_KEY, OTHER_KEY, GOOD.replace("Good signature", "BAD signature"), GOOD.split("Found")[0] + "Found 0 signatures\n",
                     GOOD.replace("(no subject)", '(no subject)\n  Signature made x using RSA key ID DBFCF71C6D9F90A6\n  Good signature from "x"').split("\nFound")[0]):
            self.w.state["show"] = show
            self.failed("not signed with the key of Fedora 44")
            self.assertIn("rpm-ostree cleanup --pending", self.w.log())
            self.as_before()

    def test_something_else_waits(self):
        for waiting in ({"origin": "ostree-unverified-registry:quay.io/fedora/fedora-kinoite:44"}, {"version": "45.1"}, {"checksum": "x"}, {"staged": False}):
            self.w.state["waiting"] = waiting
            w = self.failed("not the Fedora version")
            self.assertNotIn("ostree show", " ".join(w.log()))
            self.assertIn("rpm-ostree cleanup --pending", w.log())

    def test_download_fails(self):
        self.w.state["fails"] = ["rpm-ostree rebase"]
        self.failed("Nothing changed: this computer stays with Nizho.")
        self.as_before()

    def test_nizho_cannot_be_kept(self):
        self.w.state["fails"] = ["ostree admin pin booted"]
        w = self.failed("could not be kept")
        self.assertNotIn("rebase", " ".join(w.log()))
        self.w.state.update(fails=[], unpins=True)
        self.failed("could not be kept")
        self.assertIn("rpm-ostree cleanup --pending", self.w.log())

    def test_a_pin_of_the_person_stays(self):
        self.w.state["deployments"][0]["pinned"] = True
        self.w.state["fails"] = ["rpm-ostree rebase"]
        self.failed("stays with Nizho")
        self.assertNotIn("--unpin", " ".join(self.w.log()))
        self.w.state["fails"] = []
        w = self.w.run()
        self.assertEqual(w.code, 0, w.err)
        self.assertIn("Changed your mind", w.out)
        self.assertNotIn("--unpin booted", w.out.split("Changed your mind")[1].split("THE WAY BACK")[0])

    def test_what_was_not_taken_back_is_said(self):
        for fails, say in (("ostree admin pin --unpin", "sudo ostree admin pin --unpin booted"),
                           ("systemctl unmask", "held until you restart"), ("systemctl start", "held until you restart")):
            self.w.state["fails"] = ["rpm-ostree rebase", fails]
            w = self.failed("could not be")
            self.assertNotIn("Nothing changed", w.err, fails)
            self.assertIn(say, w.err, fails)
            self.assertEqual(w.files(), self.first)

    def test_a_file_that_cannot_be_put_back_does_not_stop_the_rest(self):
        spoiled = self.w.root / "etc/nizho/leave/nizho-left"
        self.w.state.update(show=NO_KEY, spoil=str(spoiled))
        w = self.failed("could not be")
        self.assertNotIn("Nothing changed", w.err)
        self.assertNotIn("Traceback", w.err)
        self.assertIn("/etc/nizho/leave/nizho-left", w.err)
        self.assertFalse((self.w.root / "etc/ostree/remotes.d/fedora.conf").exists())
        log = self.w.log()
        self.assertIn("systemctl start bootc-fetch-apply-updates.timer", log)

    def test_the_timer_cannot_be_held(self):
        self.w.state["fails"] = ["systemctl mask"]
        w = self.failed("timer could not be held")
        self.assertNotIn("rebase", " ".join(w.log()))
        self.assertEqual(w.files(), self.first)

    def test_no_labels(self):
        self.w.state["fails"] = ["restorecon"]
        w = self.failed("SELinux labels")
        self.assertNotIn("rebase", " ".join(w.log()))
        self.as_before()

    def test_cleanup_fails_and_is_said(self):
        self.w.state.update(show=NO_KEY, fails=["rpm-ostree cleanup"])
        w = self.failed("Before you restart, type: sudo rpm-ostree cleanup --pending")
        self.assertNotIn("Nothing changed", w.err)

    def test_stopped_in_the_middle(self):
        for sign in (signal.SIGINT, signal.SIGTERM, signal.SIGHUP):
            self.w.state["hang"] = True
            (self.w.dir / "hangs").unlink(missing_ok=True)
            p = self.w.start()
            p.stdin.write("yes\n")
            p.stdin.flush()
            for _ in range(200):
                if (self.w.dir / "hangs").exists():
                    break
                time.sleep(0.05)
            self.assertTrue((self.w.dir / "hangs").exists())
            p.send_signal(sign)
            _, err = p.communicate(timeout=20)
            self.assertEqual(p.returncode, 1, err)
            self.assertIn("Stopped. Nothing changed", err)
            log = self.w.log()
            self.assertLess(log.index("rpm-ostree cancel"), log.index("rpm-ostree cleanup --pending"))
            self.as_before()


class Left(unittest.TestCase):
    """What runs in Fedora, and in Nizho after coming back."""

    def setUp(self):
        folder = tempfile.TemporaryDirectory(prefix="nizho-left-test-")
        self.addCleanup(folder.cleanup)
        self.dir = Path(folder.name)
        self.root, self.home = self.dir / "root", self.dir / "home"
        self.home.mkdir()
        self.calls = self.dir / "calls"
        self.ctl = self.dir / "systemctl"
        self.ctl.write_text(f'#!/bin/sh\necho "$*" >> "{self.calls}"\n')
        self.ctl.chmod(0o755)

    def put(self, base, path, text, mode=0o644):
        f = base / path
        f.parent.mkdir(parents=True, exist_ok=True)
        f.write_text(text)
        f.chmod(mode)
        return f

    def nizho(self, yes):
        f = self.root / "usr/lib/nizho-release"
        self.put(self.root, "usr/lib/nizho-release", "1\n")
        if not yes:
            f.unlink()

    def run_left(self, job, script=LEFT, **env):
        return subprocess.run([sys.executable, "-I", str(script), job], capture_output=True, text=True, timeout=30,
                              env={"NIZHO_LEAVE_TEST": "1", "NIZHO_LEAVE_ROOT": str(self.root), "NIZHO_LEAVE_SYSTEMCTL": str(self.ctl),
                                   "HOME": str(self.home), **env})

    DNS = "etc/systemd/resolved.conf.d/99-nizhod-dot.conf"
    NET = "etc/NetworkManager/system-connections/Home.nmconnection"

    def test_dns_setting_goes_aside_in_fedora_only(self):
        f = self.put(self.root, self.DNS, "[Resolve]\nDNSOverTLS=yes\n")
        self.nizho(True)
        self.assertEqual(self.run_left("first-start").returncode, 0)
        self.assertTrue(f.exists())
        self.nizho(False)
        self.assertEqual(self.run_left("first-start").returncode, 0)
        self.assertFalse(f.exists())
        self.assertEqual((self.root / "etc/nizho/leave/aside" / f.name).read_text(), "[Resolve]\nDNSOverTLS=yes\n")
        self.assertEqual(self.calls.read_text(), "--no-block try-restart systemd-resolved.service\n")
        self.assertEqual(self.run_left("first-start").returncode, 0)        # and again: nothing left to do
        self.assertEqual(len(self.calls.read_text().splitlines()), 1)

    def test_zone_of_a_saved_network(self):
        text = "[connection]\nid=Home\nzone=nizho-home\ntype=wifi\n\n[wifi-security]\npsk=x\n"
        f = self.put(self.root, self.NET, text, 0o600)
        other = self.put(self.root, self.NET.replace("Home", "Work"), text.replace("nizho-home", "work"), 0o600)
        self.nizho(False)
        self.run_left("first-start")
        self.assertEqual(f.read_text(), text.replace("zone=nizho-home\n", ""))
        self.assertEqual(f.stat().st_mode & 0o777, 0o600)
        self.assertEqual(other.read_text(), text.replace("nizho-home", "work"))
        # A zone that is there, because the person changed it, keeps its name.
        f.write_text(text)
        self.put(self.root, "etc/firewalld/zones/nizho-home.xml", "<zone/>")
        self.run_left("first-start")
        self.assertEqual(f.read_text(), text)

    PANEL = ".config/plasma-org.kde.plasma.desktop-appletsrc"
    EDIT = ".local/share/plasma/plasmoids/org.kde.desktopcontainment"

    def nizho_home(self):
        self.put(self.home, self.PANEL, "nizho panel")
        self.put(self.home, ".config/kdeglobals", "nizho colours")
        self.put(self.home, ".config/autostart/nizho-privacy-tray.desktop", "tray")
        self.put(self.home, ".config/autostart/mine.desktop", "mine")
        self.put(self.home, "Documents/a.txt", "a")
        link = self.home / self.EDIT
        link.parent.mkdir(parents=True)
        link.symlink_to("/usr/share/nizho/plasma-desktop/org.kde.desktopcontainment")

    def shot(self):
        """The home folder without the program's own store."""
        store = self.home / ".local/share/nizho/leave"
        return {str(p.relative_to(self.home)): os.readlink(p) if p.is_symlink() else p.read_text()
                for p in self.home.rglob("*") if (p.is_symlink() or p.is_file()) and store not in p.parents}

    def test_in_nizho_nothing_happens(self):
        self.nizho(True)
        self.nizho_home()
        before = self.shot()
        self.assertEqual(self.run_left("desktop").returncode, 0)
        self.assertEqual(self.shot(), before)
        self.assertFalse((self.home / ".local/share/nizho").exists())

    def test_there_and_back(self):
        self.nizho_home()
        before = self.shot()
        self.nizho(False)
        self.assertEqual(self.run_left("desktop").returncode, 0)
        self.assertEqual(self.shot(), {".config/autostart/mine.desktop": "mine", "Documents/a.txt": "a"})
        self.put(self.home, self.PANEL, "fedora panel")
        self.run_left("desktop")                                            # the second sign-in in Fedora
        self.assertEqual(self.shot()[self.PANEL], "fedora panel")
        self.nizho(True)
        self.run_left("desktop")
        self.assertEqual(self.shot(), before)
        self.nizho(False)
        self.run_left("desktop")
        self.assertEqual(self.shot()[self.PANEL], "fedora panel")
        self.assertNotIn(".config/kdeglobals", self.shot())

    def test_an_own_copy_of_the_desktop_part_stays(self):
        link = self.home / self.EDIT
        link.parent.mkdir(parents=True)
        link.symlink_to(self.dir / "mine")
        self.nizho(False)
        self.run_left("desktop")
        self.assertTrue(link.is_symlink())

    def test_stopped_anywhere_nothing_is_lost(self):
        """Killed after each single change to the disk; the next sign-in finishes, and the way back gives the same files."""
        text = LEFT.read_text()
        cut = "_n = [0]\ndef _cut():\n    _n[0] += 1\n    if str(_n[0]) == os.environ.get('CUT'):\n        os._exit(9)\n"
        text = text.replace("\ndef sync_dir", "\n" + cut + "\ndef sync_dir", 1)
        text, places = re.subn(r"(?m)^( +)((?:os\.replace|\(home / rel\)\.unlink|\(state / \"moving\"\)\.unlink|saved\.mkdir)\(.*)$", r"\1\2\n\1_cut()", text)
        self.assertGreaterEqual(places, 5)
        script = self.dir / "left-cut"
        script.write_text(text)
        cuts = 0
        for n in range(1, 60):
            self.home = self.dir / f"home{n}"
            self.home.mkdir()
            self.nizho_home()
            before = self.shot()
            self.nizho(False)
            code = self.run_left("desktop", script, CUT=str(n)).returncode
            if code != 9:
                break
            cuts += 1
            self.assertEqual(self.run_left("desktop").returncode, 0)
            self.assertEqual(self.shot(), {".config/autostart/mine.desktop": "mine", "Documents/a.txt": "a"}, n)
            self.nizho(True)
            self.assertEqual(self.run_left("desktop").returncode, 0)
            self.assertEqual(self.shot(), before, n)
        self.assertGreater(cuts, 10)

    def test_started_nizho_after_a_cut_in_fedora(self):
        self.nizho_home()
        before = self.shot()
        self.nizho(False)
        self.run_left("desktop")
        (self.home / ".local/share/nizho/leave/now").write_text("nizho\n")
        (self.home / ".local/share/nizho/leave/moving").write_text("nizho-1 other\n")
        self.nizho(True)
        self.assertEqual(self.run_left("desktop").returncode, 0)
        self.assertEqual(self.shot(), before)

    def test_a_damaged_note_changes_nothing(self):
        self.nizho_home()
        self.put(self.home, ".local/share/nizho/leave/moving", "../../.. other\n")
        before = self.shot()
        self.nizho(False)
        self.assertEqual(self.run_left("desktop").returncode, 1)
        self.assertEqual(self.shot(), before)

    def test_units(self):
        unit = (LEAVE / "nizho-left.service").read_text()
        for line in ("ConditionPathExists=!/usr/lib/nizho-release", "Before=network-pre.target", "ExecStart=/usr/bin/python3 -I /etc/nizho/leave/nizho-left first-start"):
            self.assertIn(line + "\n", unit)
        self.assertEqual(subprocess.run(["sh", "-n", str(LEAVE / "nizho-left.sh")]).returncode, 0)


if __name__ == "__main__":
    unittest.main()
