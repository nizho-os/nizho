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
        Root(self, policy=with_rule(), follows=None)
        state, lines = trust.check()
        self.assertEqual(state, trust.REQUIRED)
        self.assertIn("Could not read which image", lines[0])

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
        done = root.run("repair")
        self.assertEqual(done.returncode, 0, done.stdout + done.stderr)
        self.assertEqual(root.policy()["transports"]["docker"][NIZHO], trust.RULE)
        self.assertEqual(root.file(trust.KEY).read_bytes(), KEY_TEXT)
        self.assertEqual(root.file(trust.LOOKASIDE).read_bytes(), YAML_TEXT)
        self.assertEqual(len(root.asides()), 2)  # the policy and the old key; there was no registry entry to keep
        self.assertEqual(root.leftovers(), [])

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


if __name__ == "__main__":
    unittest.main(verbosity=1)
