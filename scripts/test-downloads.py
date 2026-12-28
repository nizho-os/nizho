#!/usr/bin/env python3
"""Test the check of the published installer (scripts/release/downloads.py) with a small web server and a throwaway key.

    python3 -I scripts/test-downloads.py
"""
import base64
import hashlib
import http.server
import json
import os
import re
import subprocess
import sys
import tempfile
import threading
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
TOOL = ROOT / "scripts" / "release" / "downloads.py"
NAME = "nizho-0.9-preview-20270115.iso"
ISO = os.urandom(3_000_000)
SUM = hashlib.sha256(ISO).hexdigest()


class Place(http.server.BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def do_GET(self):
        how, kind = self.server.how, "application/octet-stream"
        data = {"good": ISO, "moved": ISO, "cut": ISO, "short": ISO[:-7], "long": ISO + b"x", "changed": ISO[:-1] + b"!",
                "page": b"<html>Your download will start shortly</html>", "gone": b""}[how]
        if how == "moved" and not self.path.startswith("/mirror"):
            self.send_response(302)
            self.send_header("Location", "/mirror" + self.path)
            return self.end_headers()
        self.send_response(404 if how == "gone" else 200)
        self.send_header("Content-Type", "text/html" if how == "page" else kind)
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data[:1_000_000] if how == "cut" else data)


class DownloadsTest(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.dir = Path(tmp.name)
        (self.dir / "scripts/release").mkdir(parents=True)
        (self.dir / "scripts/release/downloads.py").write_bytes(TOOL.read_bytes())
        for name in ("cosign", "cosign-backup", "stranger"):
            subprocess.run(["openssl", "genpkey", "-algorithm", "EC", "-pkeyopt", "ec_paramgen_curve:P-256", "-out",
                            str(self.dir / f"{name}.secret")], capture_output=True, check=True)
            subprocess.run(["openssl", "pkey", "-in", str(self.dir / f"{name}.secret"), "-pubout", "-out",
                            str(self.dir / f"{name}.pub")], capture_output=True, check=True)
        self.servers = []

    def run_tool(self, *argv, **env):
        done = subprocess.run([sys.executable, "-I", str(self.dir / "scripts/release/downloads.py"), *argv], capture_output=True, text=True,
                              env={"PATH": os.environ["PATH"], "NIZHO_DOWNLOADS_TEST": "1", "GITHUB_STEP_SUMMARY": str(self.dir / "summary"), **env})
        self.assertNotIn("Traceback", done.stderr)
        return done.returncode, done.stdout

    def note(self, size=len(ISO), key="cosign", name=NAME):
        """What the job "sign" of live-iso.yml does."""
        code, _ = self.run_tool("note", NAME=name, SHA256=SUM, BYTES=str(size), VERSION="44.20270115.390")
        self.assertEqual(code, 0)
        self.sign(key)

    def sign(self, key):
        folder = self.dir / "downloads"
        made = subprocess.run(["openssl", "dgst", "-sha256", "-sign", str(self.dir / f"{key}.secret"), str(folder / "SHA256SUMS")],
                              capture_output=True, check=True).stdout
        (folder / "SHA256SUMS.sig").write_bytes(base64.b64encode(made))

    def places(self, *hows):
        urls = []
        for how in hows:
            server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Place)
            server.how = how
            threading.Thread(target=server.serve_forever, daemon=True).start()
            self.addCleanup(server.server_close)
            self.addCleanup(server.shutdown)
            urls.append(f"http://127.0.0.1:{server.server_port}/{NAME}")
        self.write(places=urls)
        return urls

    def write(self, **changes):
        path = self.dir / "downloads/downloads.json"
        path.write_text(json.dumps({**json.loads(path.read_text()), **changes}))

    def test_two_good_places(self):
        self.note()
        urls = self.places("good", "moved")
        code, said = self.run_tool("check")
        self.assertEqual(code, 0, said)
        for part in (*urls, SUM, NAME, "Get-FileHash"):
            self.assertIn(part, (self.dir / "summary").read_text())

    def test_one_bad_place_is_enough_to_say_no(self):
        self.note()
        for how, why in (("short", "bytes"), ("long", "bytes"), ("cut", "bytes"), ("changed", "SHA-256"), ("page", "web page"), ("gone", "404")):
            with self.subTest(how=how):
                self.places("good", how)
                (self.dir / "summary").write_text("")
                code, said = self.run_tool("check")
                self.assertEqual(code, 1, said)
                self.assertIn(why, said)
                self.assertNotIn("Get-FileHash", (self.dir / "summary").read_text(), "nothing to paste into the page")

    def test_two_places_are_needed_and_they_are_not_the_same(self):
        self.note()
        self.assertEqual(self.run_tool("check")[0], 1)
        urls = self.places("good")
        self.assertEqual(self.run_tool("check")[0], 1)
        self.write(places=urls * 2)
        self.assertEqual(self.run_tool("check")[0], 1)

    def test_only_https_outside_this_test(self):
        self.note()
        self.places("good", "good")
        self.assertEqual(self.run_tool("check", NIZHO_DOWNLOADS_TEST="")[0], 1)

    def test_the_signature(self):
        self.note(key="cosign-backup")
        self.places("good", "good")
        self.assertEqual(self.run_tool("check")[0], 0, "the spare key counts too")
        self.sign("stranger")
        self.assertEqual(self.run_tool("check")[0], 1)
        self.sign("cosign")
        sums = self.dir / "downloads/SHA256SUMS"
        sums.write_text(sums.read_text().replace(SUM[:4], "0000"))
        self.assertEqual(self.run_tool("check")[0], 1)
        (self.dir / "downloads/SHA256SUMS.sig").unlink()
        self.assertEqual(self.run_tool("check")[0], 1)

    def test_nothing_offered_yet_is_said_and_is_no_error(self):
        code, said = self.run_tool("check")
        self.assertEqual(code, 0)
        self.assertIn("No installer is offered yet", said)

    def test_bad_notes_are_refused(self):
        good = {"NAME": NAME, "SHA256": SUM, "BYTES": "10", "VERSION": "44.20270115.390"}
        for bad in ({"NAME": "../x.iso"}, {"NAME": "nizho 1.iso"}, {"SHA256": "abc"}, {"BYTES": "0"}, {"BYTES": "x"}, {"VERSION": "latest"}):
            self.assertEqual(self.run_tool("note", **{**good, **bad})[0], 1, bad)


class Workflows(unittest.TestCase):
    def setUp(self):
        self.iso = (ROOT / ".github/workflows/live-iso.yml").read_text()

    def job(self, name):
        return re.search(rf"^  {name}:\n(.*?)(?=^  [a-z][a-z-]*:\n|^  #|\Z)", self.iso, re.M | re.S).group(1)

    def test_the_sum_is_signed_only_for_a_published_version_on_main_after_the_install_tests(self):
        sign = self.job("sign")
        self.assertIn("needs: [iso, test]\n", sign)
        self.assertIn("if: github.repository == 'nizho-os/nizho' && github.ref == 'refs/heads/main' && needs.iso.outputs.published != ''\n", sign)
        self.assertIn("environment: release\n", sign)
        self.assertRegex(sign, r"permissions:\n      contents: read\n    env")
        self.assertLess(sign.index("cosign sign-blob"), sign.index("downloads.py signature"))
        self.assertEqual(self.iso.count("secrets.SIGNING"), 2, "no other job sees the key")

    def test_the_iso_for_people_holds_the_published_image_itself(self):
        iso = self.job("iso")
        self.assertIn("release.py check-signature", iso)
        self.assertIn("published-$VERSION", iso)
        self.assertIn('skopeo copy --preserve-digests "docker://$PUBLISHED" "oci:$ctx/image"', iso)
        for step in ("Look for an ISO already built", "Build the Nizho image from this branch"):
            self.assertRegex(iso.split(f"- name: {step}")[1].split("- name: ")[0], r"if: .*steps\.published\.outputs\.ref == ''", step)

    def test_the_name_people_see_comes_from_the_image_and_the_day_it_was_built(self):
        body = re.search(r'            number=.*\n(?:            .*\n)*', self.iso).group(0)
        with tempfile.TemporaryDirectory() as tmp:
            Path(tmp, "sudo").write_text("#!/bin/sh\necho 0.9-preview\n")  # what /usr/lib/nizho-release holds
            Path(tmp, "sudo").chmod(0o755)
            subprocess.run(["bash", "-e", "-c", body], check=True, env={"PATH": f"{tmp}:/usr/bin:/bin", "GITHUB_OUTPUT": f"{tmp}/out",
                                                                       "VERSION": "44.20270115.390.2"})
            self.assertEqual(Path(tmp, "out").read_text(), f"name={NAME}\n")

    def look_up(self, version, ref, tags):
        """The step that looks the version up, run with a pretend skopeo and cosign."""
        body = self.iso.split("- name: Look up the published version\n")[1].split("        run: |\n")[1]
        step = "".join(l[10:] or "\n" for l in re.match(r"(?:          .*\n|\n)+", body).group(0).splitlines(True))
        with tempfile.TemporaryDirectory() as tmp:
            Path(tmp, "skopeo").write_text('#!/bin/sh\n[ "$1" = manifest-digest ] && { cat "$2"; exit; }\ntag="${3##*:}"\n'
                                           'grep "^$tag=" "$TAGS" | cut -d= -f2 | grep .\n')
            Path(tmp, "python3").write_text("#!/bin/sh\nexit 0\n")
            for tool in ("skopeo", "python3"):
                Path(tmp, tool).chmod(0o755)
            Path(tmp, "tags").write_text("".join(f"{k}={v}\n" for k, v in tags.items()))
            done = subprocess.run(["bash", "-e", "-c", step], capture_output=True, text=True, env={
                "PATH": f"{tmp}:/usr/bin:/bin", "TAGS": f"{tmp}/tags", "VERSION": version, "GITHUB_REF": ref, "RUNNER_TEMP": tmp,
                "GITHUB_OUTPUT": f"{tmp}/out", "IMAGE": "ghcr.io/nizho-os/nizho"})
            return Path(tmp, "out").read_text().strip() if done.returncode == 0 else None

    def test_only_a_published_version_and_only_from_main(self):
        a, b = "sha256:" + "a" * 64, "sha256:" + "b" * 64
        v = "44.20270115.390"
        good = {v: a, "published-" + v: a}
        self.assertEqual(self.look_up(v, "refs/heads/main", good), f"ref=ghcr.io/nizho-os/nizho@{a}")
        self.assertIsNone(self.look_up(v, "refs/heads/test/x", good))
        self.assertIsNone(self.look_up(v, "refs/heads/main", {v: a}), "never published")
        self.assertIsNone(self.look_up(v, "refs/heads/main", {v: a, "published-" + v: b}))
        for text in ("latest", "44.20270115.390; id", "", "candidate"):
            self.assertIsNone(self.look_up(text, "refs/heads/main", good), text)

    def test_the_check_runs_by_hand_and_every_month_and_can_change_nothing(self):
        body = (ROOT / ".github/workflows/downloads.yml").read_text()
        self.assertIn("workflow_dispatch:", body)
        self.assertRegex(body, r'cron: "\d+ \d+ \d+ \* \*"')
        self.assertIn("permissions:\n  contents: read\n", body)
        self.assertNotRegex(body, r": write|secrets\.")
        self.assertIn("python3 -I scripts/release/downloads.py check", body)

    def test_this_check_runs_in_ci(self):
        body = (ROOT / ".github/workflows/checks.yml").read_text()
        self.assertIn("run: python3 -I scripts/test-downloads.py", body)
        self.assertEqual(body.count('- "scripts/test-downloads.py"'), 2)
        self.assertEqual(body.count('- ".github/workflows/live-iso.yml"'), 2)


if __name__ == "__main__":
    unittest.main(verbosity=1)
