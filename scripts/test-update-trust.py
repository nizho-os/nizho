#!/usr/bin/env python3
"""nizho-update-trust in fake roots, and the repository's update commands; never touches the host's /etc.

    python3 -I scripts/test-update-trust.py

The policy reading here follows containers/image 5.39 (requirementsForImageRef, registries.d) and
bootc 1.17: see docs/UPDATE-SIGNATURES.md for the source lines. These tests cannot show that skopeo
refuses an image; the VM check list in that document does.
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
import unittest

REPO = Path(__file__).resolve().parent.parent
SCRIPT = REPO / "system" / "nizho-update-trust"
sys.dont_write_bytecode = True
loader = importlib.machinery.SourceFileLoader("nizho_update_trust", str(SCRIPT))
trust = importlib.util.module_from_spec(importlib.util.spec_from_loader(loader.name, loader))
loader.exec_module(trust)

NIZHO = "ghcr.io/nizho-os/nizho"
# Fedora 44's containers-common policy.json, shortened to the parts that matter here.
FEDORA = {
    "default": [{"type": "insecureAcceptAnything"}],
    "transports": {
        "docker": {
            "registry.access.redhat.com": [{"type": "signedBy", "keyType": "GPGKeys",
                                            "keyPath": "/etc/pki/rpm-gpg/RPM-GPG-KEY-redhat-release"}],
        },
        "docker-daemon": {"": [{"type": "insecureAcceptAnything"}]},
    },
}
KEY_TEXT = (REPO / "cosign.pub").read_bytes()
YAML_TEXT = (REPO / "system" / "containers" / "nizho.yaml").read_bytes()


def with_rule(policy=None, rule=None):
    policy = json.loads(json.dumps(policy or FEDORA))
    policy["transports"]["docker"][NIZHO] = rule or json.loads(json.dumps(trust.RULE))
    return policy


class Root:
    """A throwaway / with the files an installed Nizho has; pieces can be left out or replaced."""

    def __init__(self, test, policy=FEDORA, key=KEY_TEXT, lookaside=YAML_TEXT, follows=NIZHO + ":latest",
                 transport="registry"):
        self.dir = tempfile.TemporaryDirectory(prefix="nizho-trust-")
        test.addCleanup(self.dir.cleanup)
        self.path = Path(self.dir.name)
        self.write(trust.SHIPPED_KEY, KEY_TEXT)
        self.write(trust.SHIPPED_LOOKASIDE, YAML_TEXT)
        if policy is not None:
            self.write(trust.ETC_POLICY, policy if isinstance(policy, bytes) else json.dumps(policy, indent=4).encode())
        if key is not None:
            self.write(trust.KEY, key)
        if lookaside is not None:
            self.write(trust.LOOKASIDE, lookaside)
        if follows is not None:
            entry = {"image": {"image": {"image": follows, "transport": transport}}}
            self.write(trust.STATUS_FILE, json.dumps({"status": {"booted": entry, "staged": None}}).encode())
        trust.ROOT = str(self.path)
        os.environ["NIZHO_ROOT"] = str(self.path)
        test.addCleanup(os.environ.pop, "NIZHO_ROOT", None)

    def file(self, path):
        return self.path / path.lstrip("/")

    def write(self, path, data):
        self.file(path).parent.mkdir(parents=True, exist_ok=True)
        self.file(path).write_bytes(data)

    def policy(self):
        return json.loads(self.file(trust.ETC_POLICY).read_text())

    def leftovers(self):
        return sorted(str(f.relative_to(self.path)) for f in self.path.rglob("*") if f.name.endswith(("-tmp", ".tmp")))

    def asides(self):
        return sorted(str(f.relative_to(self.path)) for f in self.path.rglob("*.before-nizho-*"))

    def run(self, *args):
        return subprocess.run([sys.executable, "-I", str(SCRIPT), *args], capture_output=True, text=True,
                              env={"NIZHO_ROOT": str(self.path), "PATH": os.environ.get("PATH", "")})


class ScopeTest(unittest.TestCase):
    def test_scopes_follow_the_order_containers_image_uses(self):
        self.assertEqual(trust.scopes("ghcr.io/nizho-os/nizho:latest"),
                         ["ghcr.io/nizho-os/nizho:latest", "ghcr.io/nizho-os/nizho", "ghcr.io/nizho-os", "ghcr.io", "*.io"])
        self.assertEqual(trust.scopes("localhost:5000/nizho:test"),
                         ["localhost:5000/nizho:test", "localhost:5000/nizho", "localhost:5000"])
        self.assertEqual(trust.scopes("ghcr.io/nizho-os/nizho@sha256:abc")[:2],
                         ["ghcr.io/nizho-os/nizho@sha256:abc", "ghcr.io/nizho-os/nizho"])

    def test_the_most_specific_rule_wins_and_the_default_is_last(self):
        policy = with_rule()
        policy["transports"]["docker"]["ghcr.io"] = [{"type": "reject"}]
        self.assertEqual(trust.requirements(policy, NIZHO + ":latest")[0][0]["type"], "sigstoreSigned")
        self.assertEqual(trust.requirements(policy, "ghcr.io/other/image:1")[0][0]["type"], "reject")
        self.assertEqual(trust.requirements(policy, "quay.io/fedora/fedora:44")[1], "the default")
        policy["transports"]["docker"][""] = [{"type": "reject"}]
        self.assertEqual(trust.requirements(policy, "quay.io/fedora/fedora:44")[1], "the rule for all registries")


class CheckTest(unittest.TestCase):
    def test_the_shipped_layout_requires_a_signature(self):
        Root(self, policy=with_rule())
        state, lines = trust.check()
        self.assertEqual(state, trust.REQUIRED, lines)
        self.assertIn("sigstoreSigned", "\n".join(lines))

    def test_fedoras_default_alone_accepts_an_unsigned_image(self):
        Root(self)
        state, lines = trust.check()
        self.assertEqual(state, trust.OPEN, lines)
        self.assertIn("the default, insecureAcceptAnything", "\n".join(lines))

    def test_a_missing_key_is_reported_as_updates_refused(self):
        Root(self, policy=with_rule(), key=None)
        state, lines = trust.check()
        self.assertEqual(state, trust.BROKEN)
        self.assertIn(trust.KEY, "\n".join(lines))

    def test_a_missing_registry_entry_is_reported_as_updates_refused(self):
        Root(self, policy=with_rule(), lookaside=None)
        self.assertEqual(trust.check()[0], trust.BROKEN)

    def test_a_registry_entry_set_to_false_counts_as_off(self):
        Root(self, policy=with_rule(), lookaside=YAML_TEXT.replace(b"true", b"false"))
        self.assertEqual(trust.check()[0], trust.BROKEN)

    def test_default_docker_can_turn_the_lookup_on(self):
        Root(self, policy=with_rule(), lookaside=b"default-docker:\n  use-sigstore-attachments: true\n")
        self.assertEqual(trust.check()[0], trust.REQUIRED)

    def test_roots_own_policy_file_is_the_one_that_counts(self):
        root = Root(self, policy=with_rule())
        root.write("/root/.config/containers/policy.json", json.dumps(FEDORA).encode())
        state, lines = trust.check()
        self.assertEqual(state, trust.OPEN)
        self.assertIn("/root/.config/containers/policy.json", lines[0])

    def test_a_broken_or_missing_policy_file_is_cannot_tell(self):
        Root(self, policy=b"{ not json")
        self.assertEqual(trust.check()[0], trust.UNKNOWN)
        Root(self, policy=None)
        self.assertEqual(trust.check()[0], trust.UNKNOWN)

    def test_the_image_followed_is_the_one_judged(self):
        Root(self, policy=with_rule(), follows="ghcr.io/nizho-os/nizho-nvidia:latest")
        self.assertEqual(trust.check()[0], trust.OPEN)
        Root(self, policy=with_rule(), follows="localhost/nizho:dev", transport="containers-storage")
        self.assertEqual(trust.check()[0], trust.UNKNOWN)

    def test_an_unknown_followed_image_is_cannot_tell_and_no_other_image_is_judged(self):
        """T1: with no status file the tool used to judge Nizho's own address and say "required"."""
        root = Root(self, policy=with_rule(), follows=None)
        state, lines = trust.check()
        self.assertEqual(state, trust.UNKNOWN)
        self.assertIn("Could not read which image", lines[0])
        self.assertNotIn("required", "\n".join(lines))
        root.write(trust.STATUS_FILE, b'{"status": {"booted": null, "staged": null}}')
        self.assertEqual(trust.check()[0], trust.UNKNOWN)
        root.write(trust.WARNING_FILE, b"old")
        done = root.run("boot")
        self.assertEqual(done.returncode, 0)
        self.assertNotIn("a signature is required", done.stderr)
        warning = root.file(trust.WARNING_FILE).read_text()
        self.assertIn("Could not read which image", warning)
        self.assertNotIn("repair", warning)
        self.assertEqual(root.run("check", "--image", NIZHO + ":latest").returncode, trust.REQUIRED)

    @unittest.skipIf(os.geteuid() == 0, "root can look into every folder")
    def test_a_user_who_cannot_look_into_roots_home_gets_cannot_tell(self):
        """T2: root's own policy file accepted anything, and a normal user was told "required"."""
        root = Root(self, policy=with_rule())
        root.write("/root/.config/containers/policy.json", json.dumps(FEDORA).encode())
        self.assertEqual(root.run("check").returncode, trust.OPEN)
        os.chmod(root.file("/root"), 0)
        self.addCleanup(os.chmod, root.file("/root"), 0o700)
        done = root.run("check")
        self.assertEqual(done.returncode, trust.UNKNOWN, done.stdout)
        self.assertIn("sudo", done.stdout)
        self.assertNotIn("is required", done.stdout)

    @unittest.skipIf(os.geteuid() == 0, "root can read every file")
    def test_a_policy_file_the_user_may_not_read_is_cannot_tell(self):
        root = Root(self, policy=with_rule())
        os.chmod(root.file(trust.ETC_POLICY), 0)
        done = root.run("check")
        self.assertEqual(done.returncode, trust.UNKNOWN)
        self.assertIn("sudo", done.stdout)

    def test_an_address_without_a_tag_is_looked_up_as_latest(self):
        """T7: skopeo adds :latest, so a rule for that tag decides."""
        policy = with_rule()
        policy["transports"]["docker"][NIZHO + ":latest"] = [{"type": "insecureAcceptAnything"}]
        Root(self, policy=policy, follows=NIZHO)
        state, lines = trust.check()
        self.assertEqual(state, trust.OPEN, lines)
        self.assertEqual(trust.scopes(NIZHO)[:2], [NIZHO + ":latest", NIZHO])
        self.assertEqual(trust.scopes("localhost:5000/nizho")[0], "localhost:5000/nizho:latest")

    def test_one_address_in_two_registry_files_is_updates_refused(self):
        """T5b: skopeo refuses every registry image then ("defined both in")."""
        root = Root(self, policy=with_rule())
        root.write("/etc/containers/registries.d/other.yaml",
                   f"docker:\n  {NIZHO}:\n    use-sigstore-attachments: true\n".encode())
        state, lines = trust.check()
        self.assertEqual(state, trust.BROKEN, lines)
        self.assertIn("other.yaml", "\n".join(lines))
        self.assertIn("nizho.yaml", "\n".join(lines))
        # Without a rule the answer stays "accepted": the tool does not lean on the refusal.
        root.write(trust.ETC_POLICY, json.dumps(FEDORA).encode())
        state, lines = trust.check()
        self.assertEqual(state, trust.OPEN)
        self.assertIn("other.yaml", "\n".join(lines))
        # default-docker in two files is the same mistake.
        root = Root(self, policy=with_rule(), lookaside=b"default-docker:\n  use-sigstore-attachments: true\n")
        root.write("/etc/containers/registries.d/default.yaml", b"default-docker:\n  lookaside: https://example.com\n")
        self.assertEqual(trust.check()[0], trust.BROKEN)

    def test_broken_json_names_the_way_back_and_deep_json_is_no_crash(self):
        """T10, T11."""
        root = Root(self, policy=b"{ not json")
        done = root.run("check")
        self.assertEqual(done.returncode, trust.UNKNOWN)
        self.assertIn("sudo cp /usr/etc/containers/policy.json /etc/containers/policy.json", done.stdout)
        root = Root(self, policy=b"[" * 200000)
        done = root.run("check")
        self.assertEqual(done.returncode, trust.UNKNOWN, done.stderr[-300:])
        self.assertNotIn("Traceback", done.stderr)
        done = root.run("boot")
        self.assertEqual(done.returncode, 0, done.stderr[-300:])
        self.assertNotIn("Traceback", done.stderr)
        self.assertEqual(root.file(trust.ETC_POLICY).read_bytes(), b"[" * 200000)
        self.assertTrue(root.file(trust.WARNING_FILE).exists())

    def test_another_key_in_the_rule_is_pointed_out(self):
        rule = [{"type": "sigstoreSigned", "keyPath": "/etc/pki/containers/other.pub",
                 "signedIdentity": {"type": "matchRepository"}}]
        root = Root(self, policy=with_rule(rule=rule))
        root.write("/etc/pki/containers/other.pub", b"-----BEGIN PUBLIC KEY-----\nother\n-----END PUBLIC KEY-----\n")
        state, lines = trust.check()
        self.assertEqual(state, trust.REQUIRED)
        self.assertIn("none of the rule's key files equals", "\n".join(lines))

    def test_check_changes_nothing_and_its_exit_code_is_the_state(self):
        root = Root(self)
        before = {f: f.read_bytes() for f in root.path.rglob("*") if f.is_file()}
        self.assertEqual(root.run("check").returncode, trust.OPEN)
        self.assertEqual(root.run().returncode, trust.OPEN)
        self.assertEqual(root.run("check", "--image", "registry.access.redhat.com/ubi9:latest").returncode, trust.BROKEN)
        self.assertEqual(root.run("check", "--bogus").returncode, 2)
        self.assertEqual({f: f.read_bytes() for f in root.path.rglob("*") if f.is_file()}, before)

    def test_the_wording_claims_no_more_than_the_mechanism(self):
        text = SCRIPT.read_text().lower()
        for word in ("secure ", "protected", "verified", "100%", "safe ", "guarantee"):
            self.assertFalse(word in text.replace("insecure", "").replace("unverified", ""), word)


class BootTest(unittest.TestCase):
    def test_a_policy_without_the_rule_gets_it_once_and_everything_else_stays(self):
        edited = json.loads(json.dumps(FEDORA))
        edited["transports"]["docker"]["registry.example.com"] = [{"type": "reject"}]
        root = Root(self, policy=edited)
        original = root.file(trust.ETC_POLICY).read_bytes()
        self.assertEqual(root.run("boot").returncode, 0)
        after = root.policy()
        self.assertEqual(after["transports"]["docker"].pop(NIZHO), trust.RULE)
        self.assertEqual(after, edited)
        self.assertEqual(len(root.asides()), 1)
        self.assertEqual(root.file("/" + root.asides()[0]).read_bytes(), original)
        self.assertTrue(root.file(trust.STAMP).exists())
        self.assertFalse(root.file(trust.WARNING_FILE).exists())
        self.assertEqual(root.leftovers(), [])
        self.assertEqual(root.run("check").returncode, trust.REQUIRED)

    def test_a_rule_removed_after_the_one_time_run_is_not_added_again_but_is_reported(self):
        root = Root(self)
        root.run("boot")
        root.write(trust.ETC_POLICY, json.dumps(FEDORA).encode())
        self.assertEqual(root.run("boot").returncode, 0)
        self.assertNotIn(NIZHO, root.policy()["transports"]["docker"])
        warning = root.file(trust.WARNING_FILE).read_text()
        self.assertIn("No signature is asked for", warning)
        self.assertIn("sudo /usr/libexec/nizho-update-trust repair", warning)

    def test_an_entry_somebody_wrote_is_left_alone(self):
        for rule in ([{"type": "insecureAcceptAnything"}],
                     [{"type": "sigstoreSigned", "keyPaths": [trust.KEY, "/etc/pki/containers/candidate.pub"],
                       "signedIdentity": {"type": "matchRepository"}}]):
            root = Root(self, policy=with_rule(rule=rule))
            root.write("/etc/pki/containers/candidate.pub", b"x")
            before = root.file(trust.ETC_POLICY).read_bytes()
            root.run("boot")
            self.assertEqual(root.file(trust.ETC_POLICY).read_bytes(), before)
            self.assertEqual(root.asides(), [])
            self.assertTrue(root.file(trust.STAMP).exists())

    def test_a_wider_rule_that_already_decides_is_left_alone(self):
        policy = json.loads(json.dumps(FEDORA))
        policy["transports"]["docker"]["ghcr.io/nizho-os"] = [{"type": "reject"}]
        root = Root(self, policy=policy)
        before = root.file(trust.ETC_POLICY).read_bytes()
        root.run("boot")
        self.assertEqual(root.file(trust.ETC_POLICY).read_bytes(), before)

    def test_no_rule_is_added_when_it_would_make_every_update_be_refused(self):
        root = Root(self, key=b"-----BEGIN PUBLIC KEY-----\nsomeone else\n-----END PUBLIC KEY-----\n")
        before = root.file(trust.ETC_POLICY).read_bytes()
        root.run("boot")
        self.assertEqual(root.file(trust.ETC_POLICY).read_bytes(), before)
        root = Root(self, lookaside=None)
        root.write("/etc/containers/registries.d/zz-off.yaml",
                   f"docker:\n  {NIZHO}:latest:\n    use-sigstore-attachments: false\n".encode())
        before = root.file(trust.ETC_POLICY).read_bytes()
        root.run("boot")
        self.assertEqual(root.file(trust.ETC_POLICY).read_bytes(), before)
        self.assertFalse(root.file(trust.STAMP).exists())

    def test_the_stamp_is_in_etc_so_a_fresh_etc_gets_the_rule_again(self):
        """T4: repair, go back a version, update again. The new /etc comes from the old one (no rule),
        /var is shared. A stamp in /var would say "done" for a policy file it never saw."""
        root = Root(self)
        root.run("boot")
        self.assertTrue(root.file("/etc/nizho/update-trust-1.done").exists())
        self.assertEqual([str(f) for f in root.path.rglob("*") if "var" in f.relative_to(root.path).parts], [])
        # The /etc of the version gone back to, carried into the next update: as before the repair.
        root.write(trust.ETC_POLICY, json.dumps(FEDORA).encode())
        for name in root.asides():
            root.file("/" + name).unlink()
        root.file(trust.STAMP).unlink()
        self.assertEqual(root.run("check").returncode, trust.OPEN)
        root.run("boot")
        self.assertEqual(root.policy()["transports"]["docker"][NIZHO], trust.RULE)
        self.assertEqual(root.run("check").returncode, trust.REQUIRED)
        self.assertTrue(root.file(trust.STAMP).exists())

    def test_an_old_stamp_in_var_without_a_sign_in_this_etc_does_not_count(self):
        root = Root(self)
        root.write(trust.OLD_STAMP, b"2026-12-22\n")
        root.run("boot")
        self.assertEqual(root.policy()["transports"]["docker"][NIZHO], trust.RULE)
        self.assertTrue(root.file(trust.STAMP).exists())
        self.assertFalse(root.file(trust.OLD_STAMP).exists())

    def test_an_old_stamp_in_var_counts_when_the_earlier_run_changed_this_etc(self):
        """The copy the earlier run made is still next to the policy file: a rule removed by hand stays out."""
        root = Root(self)
        root.write(trust.OLD_STAMP, b"2026-12-22\n")
        root.write(trust.ETC_POLICY + ".before-nizho-20261222-101500", json.dumps(FEDORA).encode())
        before = root.file(trust.ETC_POLICY).read_bytes()
        root.run("boot")
        self.assertEqual(root.file(trust.ETC_POLICY).read_bytes(), before)
        self.assertIn(trust.OLD_STAMP, root.file(trust.STAMP).read_text())
        self.assertFalse(root.file(trust.OLD_STAMP).exists())
        self.assertIn("No signature is asked for", root.file(trust.WARNING_FILE).read_text())

    def test_boot_never_replaces_a_registry_file_that_is_there(self):
        """T5a: an edited nizho.yaml, with entries for other registries, was replaced."""
        edited = (f"docker:\n  {NIZHO}:\n    use-sigstore-attachments: false\n"
                  "  registry.example.com:\n    lookaside: https://example.com/sigs\n").encode()
        root = Root(self, lookaside=edited)
        before = {f: f.read_bytes() for f in root.path.rglob("*") if f.is_file()}
        for _ in range(2):
            self.assertEqual(root.run("boot").returncode, 0)
            root.file(trust.WARNING_FILE).unlink()
            self.assertEqual({f: f.read_bytes() for f in root.path.rglob("*") if f.is_file()}, before)
        self.assertEqual(root.run("check").returncode, trust.OPEN)

    def test_boot_adds_no_second_entry_for_a_repository_another_file_names(self):
        """T5b, T5c: a second entry made skopeo refuse every registry image, and with a file that sorts
        after nizho.yaml every start left one more copy."""
        for name in ("aa-site.yaml", "zz-site.yaml"):
            root = Root(self, lookaside=None)
            root.write(f"/etc/containers/registries.d/{name}",
                       f"docker:\n  {NIZHO}:\n    use-sigstore-attachments: false\n".encode())
            before = {f: f.read_bytes() for f in root.path.rglob("*") if f.is_file()}
            for _ in range(2):
                root.run("boot")
                root.file(trust.WARNING_FILE).unlink()
                self.assertEqual({f: f.read_bytes() for f in root.path.rglob("*") if f.is_file()}, before, name)
            done = root.run("repair")
            self.assertNotEqual(done.returncode, 0)
            self.assertIn(name, done.stdout)
            self.assertEqual({f: f.read_bytes() for f in root.path.rglob("*") if f.is_file()}, before, name)

    def test_a_registry_file_that_turns_the_lookup_on_elsewhere_is_enough(self):
        root = Root(self, lookaside=None)
        root.write("/etc/containers/registries.d/site.yaml",
                   f"docker:\n  {NIZHO}:\n    use-sigstore-attachments: true\n".encode())
        root.run("boot")
        self.assertFalse(root.file(trust.LOOKASIDE).exists())
        self.assertEqual(root.run("check").returncode, trust.REQUIRED)

    def test_the_repair_hint_is_only_shown_for_nizhos_own_repository(self):
        """T6."""
        root = Root(self, policy=with_rule(), follows="ghcr.io/nizho-os/nizho-nvidia:latest")
        root.run("boot")
        warning = root.file(trust.WARNING_FILE).read_text()
        self.assertIn("No signature is asked for", warning)
        self.assertNotIn("To put Nizho's rule back", warning)
        done = root.run("repair")
        self.assertEqual(done.returncode, trust.OPEN, done.stdout)
        self.assertIn("nizho-nvidia", done.stdout)

    def test_a_linked_policy_file_is_left_alone_at_a_start(self):
        """T8: the link was replaced by a plain file."""
        root = Root(self, policy=None)
        root.write("/etc/containers/site/policy.json", json.dumps(FEDORA).encode())
        os.symlink("site/policy.json", root.file(trust.ETC_POLICY))
        root.run("boot")
        self.assertTrue(root.file(trust.ETC_POLICY).is_symlink())
        self.assertEqual(json.loads(root.file("/etc/containers/site/policy.json").read_text()), FEDORA)
        self.assertFalse(root.file(trust.STAMP).exists())
        self.assertEqual(root.asides(), [])

    def test_missing_key_and_registry_entry_are_put_back_with_the_rule(self):
        root = Root(self, key=None, lookaside=None)
        root.run("boot")
        self.assertEqual(root.file(trust.KEY).read_bytes(), KEY_TEXT)
        self.assertEqual(root.file(trust.LOOKASIDE).read_bytes(), YAML_TEXT)
        self.assertEqual(root.run("check").returncode, trust.REQUIRED)

    def test_an_unreadable_policy_is_not_touched_and_is_tried_again(self):
        root = Root(self, policy=b"{ not json")
        root.run("boot")
        self.assertEqual(root.file(trust.ETC_POLICY).read_bytes(), b"{ not json")
        self.assertFalse(root.file(trust.STAMP).exists())
        self.assertTrue(root.file(trust.WARNING_FILE).exists())
        root.write(trust.ETC_POLICY, json.dumps(FEDORA).encode())
        root.run("boot")
        self.assertEqual(root.policy()["transports"]["docker"][NIZHO], trust.RULE)

    def test_roots_own_policy_is_never_changed(self):
        root = Root(self)
        root.write("/root/.config/containers/policy.json", json.dumps(FEDORA).encode())
        before = root.file(trust.ETC_POLICY).read_bytes()
        root.run("boot")
        self.assertEqual(root.file(trust.ETC_POLICY).read_bytes(), before)
        self.assertEqual(json.loads(root.file("/root/.config/containers/policy.json").read_text()), FEDORA)
        self.assertFalse(root.file(trust.STAMP).exists())

    def test_the_file_mode_is_kept(self):
        root = Root(self)
        os.chmod(root.file(trust.ETC_POLICY), 0o600)
        root.run("boot")
        self.assertEqual(os.stat(root.file(trust.ETC_POLICY)).st_mode & 0o777, 0o600)

    def test_boot_exits_zero_even_when_nothing_can_be_read(self):
        root = Root(self, policy=None, follows=None)
        self.assertEqual(root.run("boot").returncode, 0)


class RepairTest(unittest.TestCase):
    def test_repair_replaces_a_weakened_entry_a_wrong_key_and_a_missing_registry_entry(self):
        root = Root(self, policy=with_rule(rule=[{"type": "insecureAcceptAnything"}]), key=b"wrong", lookaside=None)
        root.write(trust.WARNING_FILE, b"old")
        done = root.run("repair")
        self.assertEqual(done.returncode, 0, done.stdout + done.stderr)
        self.assertFalse(root.file(trust.WARNING_FILE).exists(), "it would go on saying that no signature is asked for")
        self.assertEqual(root.policy()["transports"]["docker"][NIZHO], trust.RULE)
        self.assertEqual(root.file(trust.KEY).read_bytes(), KEY_TEXT)
        self.assertEqual(root.file(trust.LOOKASIDE).read_bytes(), YAML_TEXT)
        self.assertEqual(len(root.asides()), 2)  # the policy and the old key; there was no registry entry to keep
        self.assertEqual(root.leftovers(), [])

    def test_repair_writes_through_a_linked_policy_file_and_keeps_the_link(self):
        """T8."""
        root = Root(self, policy=None)
        root.write("/etc/containers/site/policy.json", json.dumps(FEDORA).encode())
        os.symlink("site/policy.json", root.file(trust.ETC_POLICY))
        done = root.run("repair")
        self.assertEqual(done.returncode, 0, done.stdout + done.stderr)
        self.assertTrue(root.file(trust.ETC_POLICY).is_symlink())
        self.assertEqual(json.loads(root.file("/etc/containers/site/policy.json").read_text())
                         ["transports"]["docker"][NIZHO], trust.RULE)
        self.assertEqual(root.leftovers(), [])

    def test_repair_stops_when_two_registry_files_name_one_address(self):
        root = Root(self)
        root.write("/etc/containers/registries.d/other.yaml",
                   b"docker:\n  registry.example.com:\n    lookaside: https://a\n")
        root.write("/etc/containers/registries.d/third.yaml",
                   b"docker:\n  registry.example.com:\n    lookaside: https://b\n")
        before = {f: f.read_bytes() for f in root.path.rglob("*") if f.is_file()}
        done = root.run("repair")
        self.assertNotEqual(done.returncode, 0)
        self.assertIn("third.yaml", done.stdout)
        self.assertEqual({f: f.read_bytes() for f in root.path.rglob("*") if f.is_file()}, before)

    def test_repair_on_a_whole_system_changes_nothing(self):
        root = Root(self, policy=with_rule())
        before = {f: f.read_bytes() for f in root.path.rglob("*") if f.is_file()}
        done = root.run("repair")
        self.assertEqual(done.returncode, 0)
        self.assertIn("nothing was changed", done.stdout)
        self.assertEqual({f: f.read_bytes() for f in root.path.rglob("*") if f.is_file()}, before)

    def test_repair_starts_from_the_usr_policy_when_etc_has_none(self):
        root = Root(self, policy=None)
        root.write(trust.USR_POLICY, json.dumps(FEDORA).encode())
        self.assertEqual(root.run("repair").returncode, 0)
        self.assertEqual(root.policy()["transports"]["docker"][NIZHO], trust.RULE)
        self.assertEqual(root.policy()["default"], FEDORA["default"])


class RepositoryTest(unittest.TestCase):
    """What the image and our own commands do, read from the repository."""

    def test_the_tool_and_the_containerfile_write_the_same_rule(self):
        text = (REPO / "Containerfile").read_text()
        for piece in ('"ghcr.io/nizho-os/nizho"', '"type": "sigstoreSigned"', f'"keyPath": "{trust.KEY}"',
                      '"signedIdentity": {"type": "matchRepository"}',
                      f"COPY cosign.pub {trust.KEY}", f"COPY cosign.pub {trust.SHIPPED_KEY}",
                      f"COPY system/containers/nizho.yaml {trust.LOOKASIDE}",
                      f"COPY system/containers/nizho.yaml {trust.SHIPPED_LOOKASIDE}",
                      "COPY system/nizho-update-trust /usr/libexec/nizho-update-trust"):
            self.assertIn(piece, text, piece)
        self.assertRegex(text, r"systemctl enable [^\n]*nizho-update-trust\.service")
        self.assertRegex(text, r"chmod 755 [^\n]*/usr/libexec/nizho-update-trust")

    def test_the_containerfile_keeps_the_policy_default(self):
        line = next(l for l in (REPO / "Containerfile").read_text().split("RUN ") if "sigstoreSigned" in l)
        self.assertNotIn('"default"', line)
        self.assertNotIn("reject", line)

    def test_the_shipped_registry_entry_turns_the_lookup_on(self):
        root = Root(self, policy=with_rule())
        self.assertTrue(trust.attachments_on(NIZHO + ":latest"))
        self.assertFalse(trust.attachments_on("ghcr.io/nizho-os/nizho-nvidia:latest"))
        del root

    def test_no_command_of_ours_turns_the_policy_off_or_uses_the_form_that_refuses_everything(self):
        """--enforce-container-sigpolicy / ostree-image-signed make bootc 1.17 refuse every fetch while the
        policy default is insecureAcceptAnything (ostree-ext store.rs check_sigverify); the other words take
        the policy out of the fetch."""
        tracked = subprocess.run(["git", "ls-files", "-z"], cwd=REPO, capture_output=True, check=True).stdout.decode()
        banned = re.compile(r"--enforce-container-sigpolicy|ostree-image-signed:|--insecure-policy|"
                            r"--disable-verification|CONTAINERS_POLICY_JSON|--signature-policy")
        allowed = {"scripts/test-update-trust.py", "system/nizho-update-trust", "scripts/test-nizho-upgrade.py"}
        hits = []
        for name in tracked.split("\0"):
            path = REPO / name
            if not name or name in allowed or name.startswith("docs/") or name.endswith(".md") or not path.is_file():
                continue
            if not (name.startswith(("system/", "scripts/", ".github/", "nizho-install/", "nizhod/"))
                    or name.startswith("nizho-shell/") and name.endswith(".rs") or name == "Containerfile"):
                continue
            try:
                text = path.read_text()
            except (UnicodeDecodeError, OSError):
                continue
            hits += [f"{name}: {m.group(0)}" for m in banned.finditer(text)]
        self.assertEqual(hits, [])

    def test_every_install_and_switch_of_ours_names_the_signed_repository_as_the_update_source(self):
        apply = (REPO / "nizho-install" / "src" / "apply.rs").read_text()
        self.assertIn('"--target-imgref", &p.target_imgref', apply)
        for name in (".github/workflows/disk.yml", "scripts/make-disk.sh", "system/installer/config.toml"):
            text = (REPO / name).read_text()
            self.assertTrue(re.search(r"--target-imgref\s+(\"\$IMAGE:latest\"|ghcr\.io/nizho-os/nizho:latest)", text)
                            or "bootc switch --mutate-in-place --transport registry ghcr.io/nizho-os/nizho:latest" in text,
                            name)

    def test_the_unit_cannot_fail_a_boot_and_runs_after_the_status_file(self):
        unit = (REPO / "system" / "systemd" / "nizho-update-trust.service").read_text()
        self.assertIn("ExecStart=/usr/libexec/nizho-update-trust boot", unit)
        self.assertIn("After=nizho-bootc-status.service", unit)
        self.assertIn("Type=oneshot", unit)

    def test_the_unit_is_limited_to_the_folders_the_tool_writes_and_runs_before_the_automatic_update(self):
        """T12. Every folder the tool writes below must be writable for the unit, and nothing wider."""
        lines = (REPO / "system" / "systemd" / "nizho-update-trust.service").read_text().splitlines()
        for line in ("Before=bootc-fetch-apply-updates.service", "NoNewPrivileges=yes", "PrivateNetwork=yes",
                     "ProtectSystem=strict", "ProtectHome=read-only", "ConfigurationDirectory=nizho",
                     "RuntimeDirectory=nizho", "RuntimeDirectoryPreserve=yes"):
            self.assertIn(line, lines)
        writable = next(l for l in lines if l.startswith("ReadWritePaths=")).split("=", 1)[1].split()
        self.assertEqual(sorted(w.lstrip("-") for w in writable),
                         ["/etc/containers", "/etc/pki/containers", "/var/lib/nizho"])
        writable = [w.lstrip("-") for w in writable] + ["/etc/nizho", "/run/nizho"]
        for path in (trust.ETC_POLICY, trust.KEY, trust.LOOKASIDE, trust.STAMP, trust.WARNING_FILE, trust.OLD_STAMP):
            self.assertTrue(any(path.startswith(w + "/") for w in writable), path)

    def test_the_document_says_no_more_than_the_tool_does(self):
        """T3, T9, T14, T15 and the places the document names."""
        text = (REPO / "docs" / "UPDATE-SIGNATURES.md").read_text()
        flat = " ".join(text.split())
        self.assertNotIn("fails closed", flat)
        self.assertNotIn("any user can run it", flat)
        self.assertNotIn("no wider rule decides", flat)
        self.assertNotIn("/var/lib/nizho/update-trust-1.done`) it adds", flat)
        for piece in ("Without the rule, unsigned images are accepted. Without the key or the lookup entry, "
                      "every update is refused.",
                      "A Nizho computer with the shipped policy refuses",
                      "no wider rule asks for a signature or rejects the image",
                      "`check` does not notice this",
                      "Run it with sudo",
                      f"stamp `{trust.STAMP}`",
                      f"sudo cp {trust.SHIPPED_ETC_POLICY} {trust.ETC_POLICY}"):
            self.assertIn(piece, flat, piece)


if __name__ == "__main__":
    unittest.main(verbosity=1)
