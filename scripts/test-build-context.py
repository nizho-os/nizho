#!/usr/bin/env python3
"""Check that the repository's layout and the files that point into it agree, offline.

    python3 -I scripts/test-build-context.py

The image is built from this repository, so a moved or renamed folder breaks the build an hour in, after the
longest part of it. These tests catch that in seconds: every file the Containerfile copies must exist, no copied
source may be hidden by .containerignore, every path the CI workflows pass to a tool must exist, every folder the
README lists must exist, and every relative link in the Markdown files must lead somewhere.
"""
import fnmatch
import re
import shlex
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent


def tracked():
    out = subprocess.run(["git", "ls-files", "-z"], cwd=ROOT, capture_output=True, check=True).stdout
    return [f for f in out.decode().split("\0") if f and (ROOT / f).exists()]


def containerfile_sources():
    """Yield (line number, source) for every COPY or ADD that reads from the repository, not from another stage."""
    lines = (ROOT / "Containerfile").read_text().splitlines()
    i = 0
    while i < len(lines):
        start, line = i + 1, lines[i]
        while line.rstrip().endswith("\\") and i + 1 < len(lines):
            i += 1
            line = line.rstrip()[:-1] + " " + lines[i].strip()
        i += 1
        if not re.match(r"\s*(COPY|ADD)\s", line):
            continue
        words = shlex.split(line, comments=True)[1:]
        flags = [w for w in words if w.startswith("--")]
        args = [w for w in words if not w.startswith("--")]
        if any(f.startswith("--from") for f in flags) or len(args) < 2:
            continue
        for src in args[:-1]:
            if not src.startswith(("http://", "https://")):
                yield start, src


class BuildContextTests(unittest.TestCase):
    def test_every_file_the_containerfile_copies_exists(self):
        missing = [f"line {n}: {s}" for n, s in containerfile_sources()
                   if not list(ROOT.glob(s.rstrip("/")))]
        self.assertEqual(missing, [], "COPY sources that are not in the repository")

    def test_the_containerfile_copies_something(self):
        self.assertGreater(len(list(containerfile_sources())), 50)

    def test_nothing_the_image_needs_is_hidden_by_containerignore(self):
        patterns = [p.strip() for p in (ROOT / ".containerignore").read_text().splitlines()
                    if p.strip() and not p.startswith("#") and not p.startswith("!")]
        hidden = []
        for n, src in containerfile_sources():
            for p in patterns:
                flat = p.rstrip("/")
                # A pattern without a slash is matched from the top of the build
                # context and its * stops at /, so *.png hides logo.png but not
                # desktop/wallpapers/ribbon-light.png. A match on the first
                # folder also hides everything inside it.
                top = src.rstrip("/").split("/")[0]
                if "/" not in flat and not flat.startswith("**") and fnmatch.fnmatch(top, flat):
                    hidden.append(f"line {n}: {src} matches {p}")
        self.assertEqual(hidden, [])

    def test_quick_share_is_built_only_when_asked_for(self):
        text = (ROOT / "Containerfile").read_text()
        self.assertEqual(re.findall(r"^ARG NIZHO_QUICK_SHARE.*", text, re.M), ["ARG NIZHO_QUICK_SHARE=0"])
        self.assertEqual(re.findall(r"^COPY .*/quick.*", text, re.M), ["COPY --from=shell-builder /quick/ /"])
        self.assertNotIn("nizho-send-quick", text.split("AS applib-builder")[1], "only /quick brings it into the image")
        step = re.search(r"^ARG NIZHO_QUICK_SHARE=0\nRUN ((?:.*\\\n)*.*)", text, re.M).group(1)
        for value, features, files in (
                ("0", False, []),
                ("1", True, ["libexec/nizho-send-quick", "share/licenses/nizho-send-quick/NOTICE.md",
                             "share/licenses/nizho-send-quick/THIRD-PARTY-LICENSES.txt"]),
                ("yes", None, [])):
            with self.subTest(value=value), tempfile.TemporaryDirectory() as folder:
                folder = Path(folder)
                (folder / "build/target/release").mkdir(parents=True)
                (folder / "build/nizho-send-quick").symlink_to(ROOT / "nizho-shell/nizho-send-quick")
                cargo = folder / "cargo"
                cargo.write_text(f'#!/bin/sh\necho "$*" >> {folder}/log\n: > target/release/nizho-send-quick\n')
                cargo.chmod(0o755)
                done = subprocess.run(["sh", "-c", step.replace(" /quick/", f" {folder}/quick/")], cwd=folder / "build",
                                      env={"PATH": f"{folder}:/usr/bin:/bin", "NIZHO_QUICK_SHARE": value}, capture_output=True)
                self.assertEqual(done.returncode, 1 if features is None else 0, done.stderr)
                log = (folder / "log").read_text() if (folder / "log").exists() else ""
                self.assertEqual("quick-share" in log, bool(features), log)
                usr = folder / "quick/usr"
                self.assertEqual(sorted(str(f.relative_to(usr)) for f in usr.rglob("*") if f.is_file()), files)

    def test_only_test_branches_get_quick_share(self):
        """The build step of image.yml, run with a pretend podman."""
        workflows = ROOT / ".github" / "workflows"
        self.assertEqual([f.name for f in workflows.glob("*.yml") if "QUICK_SHARE" in f.read_text()], ["image.yml"])
        text = (workflows / "image.yml").read_text()
        self.assertEqual(text.count("podman build"), 1)
        step = re.search(r"      - name: Build\n(?:        #.*\n)*(?:        env:\n(?:          .*\n)+)?        run: \|\n((?:          .*\n)+)", text).group(1)
        step = re.sub(r"\$\{\{.*?\}\}", "x", step)
        for ref, value in (("refs/heads/main", 0), ("refs/pull/12/merge", 0), ("refs/heads/feat/test/x", 0), ("refs/heads/tests", 0),
                           ("refs/tags/test/1", 0), ("refs/heads/test/nizho-30dec", 1), ("refs/heads/test/start-1", 1)):
            with self.subTest(ref=ref), tempfile.TemporaryDirectory() as folder:
                sudo = Path(folder) / "sudo"
                sudo.write_text('#!/bin/sh\nprintf "%s\\n" "$@"\n')
                sudo.chmod(0o755)
                version = "44.20270120.400" if ref == "refs/heads/main" else ""
                said = subprocess.run(["bash", "-e", "-c", step], capture_output=True, text=True, check=True,
                                      env={"PATH": f"{folder}:/usr/bin:/bin", "GITHUB_REF": ref, "VERSION": version})
                said = said.stdout.splitlines()
                self.assertEqual([s for s in said if "QUICK_SHARE" in s], [f"NIZHO_QUICK_SHARE={value}"])
                self.assertEqual([s for s in said if "image.version" in s],
                                 ["org.opencontainers.image.version=" + version] if version else [])
                self.assertNotIn("", said)
                self.assertFalse([s for s in said if "NIZHO_BREAK" in s])
                # Parts are broken on purpose only on test branches, and only parts with plain names.
                for typed, good in (("dock wheel", True), ("all", True), ("$(id)", False), ("a\nb", False), ("x=1", False)):
                    done = subprocess.run(["bash", "-e", "-c", step], capture_output=True, text=True,
                                          env={"PATH": f"{folder}:/usr/bin:/bin", "GITHUB_REF": ref, "VERSION": version, "BREAK_PARTS": typed})
                    self.assertEqual(done.returncode == 0, good and value == 1, (typed, done.stdout))
                    self.assertEqual(f"NIZHO_BREAK={typed}" in done.stdout.splitlines(), good and value == 1)

    def test_the_paths_the_workflows_pass_to_shellcheck_exist(self):
        bad = []
        for wf in (ROOT / ".github" / "workflows").glob("*.yml"):
            for line in wf.read_text().splitlines():
                m = re.search(r"\b(shellcheck|bash -n)\s+(.*)", line)
                if not m or "run:" not in line and not line.strip().startswith("run"):
                    continue
                for word in shlex.split(m.group(2).split("&&")[0].split("||")[0], comments=True):
                    if word.startswith("-") or word in ("bash", "sh"):    # -s takes the shell's name
                        continue
                    if not (ROOT / word).exists():
                        bad.append(f"{wf.name}: {word}")
        self.assertEqual(bad, [])

    def test_the_folders_the_readme_lists_exist(self):
        text = (ROOT / "README.md").read_text()
        block = re.search(r"## Repository\s+```\n(.*?)```", text, re.S)
        self.assertIsNotNone(block, "README has no Repository section")
        missing = []
        for line in block.group(1).splitlines():
            for name in re.findall(r"(?:^|\s{2,})([A-Za-z0-9_.][\w.\-/]*)(?=\s{2,}|\s*$)", line):
                if name.endswith("/") or "." in name or "-" in name or name == "Containerfile":
                    if not (ROOT / name.rstrip("/")).exists():
                        missing.append(name)
        self.assertEqual(missing, [], "README lists paths that are not there")

    def test_relative_markdown_links_lead_somewhere(self):
        broken = []
        for f in tracked():
            if not f.endswith(".md") or "/target/" in f:
                continue
            base = (ROOT / f).parent
            for target in re.findall(r"\]\(([^)\s]+)\)", (ROOT / f).read_text(errors="ignore")):
                target = target.split("#")[0]
                if not target or target.startswith(("http://", "https://", "mailto:", "/")):
                    continue
                if not (base / target).exists():
                    broken.append(f"{f}: {target}")
        self.assertEqual(broken, [], "links to files that are not there")


if __name__ == "__main__":
    sys.exit(unittest.main(verbosity=1))
