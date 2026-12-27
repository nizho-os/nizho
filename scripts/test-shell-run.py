#!/usr/bin/env python3
"""How the bar widgets start programs: the helper, and that every widget uses it.

Plasma's "executable" data engine keeps all a program prints in plasmashell's memory until the
program ends. So no widget may hand it a program directly: apps go through
`nizho-shell-run app|cmd` (own systemd unit, nothing printed back) and short commands through
`nizho-shell-run read <seconds>` (time limit, at most 8 KiB back). The first half runs the
helper against a fake kstart; the second half reads every QML file under desktop/ and fails
when one starts a program the old way.

The desktop widgets share one starter (RunCommand.qml); widget_faults() below reads every file for it.
What this cannot see: a starter reached without writing its name, for example through a list of an
item's children, and what a command does once it runs. Both need a person to read the change.

    python3 -I scripts/test-shell-run.py
"""
import os
import re
import subprocess
import tempfile
import time
import unittest
import uuid
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SCRIPT = ROOT / "system" / "nizho-shell-run"
HELPER = "/usr/libexec/nizho-shell-run "

# The fake records its arguments and prints a lot, to show none of it comes back.
FAKE_KSTART = '#!/bin/sh\nprintf "%s\\n" "$*" >> "$FAKE_LOG"\nhead -c 300000 /dev/zero | tr "\\0" x\nhead -c 300000 /dev/zero | tr "\\0" y >&2\n'


class HelperTest(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.bin = self.root / "bin"
        self.bin.mkdir()
        fake = self.bin / "kstart"
        fake.write_text(FAKE_KSTART)
        fake.chmod(0o755)
        self.log = self.root / "log"

    def run_helper(self, *args):
        env = {"PATH": f"{self.bin}:/usr/bin:/bin", "FAKE_LOG": str(self.log)}
        return subprocess.run(["bash", str(SCRIPT), *args], env=env, capture_output=True, timeout=60)

    def started(self):
        return self.log.read_text().splitlines() if self.log.exists() else []

    def test_app_goes_to_kstart_and_prints_nothing(self):
        r = self.run_helper("app", "org.nizho.wifi")
        self.assertEqual(r.returncode, 0)
        self.assertEqual(self.started(), ["--application org.nizho.wifi"])
        self.assertEqual((r.stdout, r.stderr), (b"", b""))

    def test_cmd_goes_to_kstart_and_prints_nothing(self):
        r = self.run_helper("cmd", "env", "NIZHO_SETTINGS_PAGE=Devices/phone", "nizho-settings-gtk")
        self.assertEqual(r.returncode, 0)
        self.assertEqual(self.started(), ["-- env NIZHO_SETTINGS_PAGE=Devices/phone nizho-settings-gtk"])
        self.assertEqual((r.stdout, r.stderr), (b"", b""))

    def test_read_passes_output_and_status(self):
        r = self.run_helper("read", "5", "sh", "-c", "echo enabled; exit 3")
        self.assertEqual(r.stdout, b"enabled\n")
        self.assertEqual(r.returncode, 3)
        self.assertEqual(self.started(), [])

    def child(self):
        """A program that never ends by itself, found again by a name no other process has."""
        marker = "nizho-shell-run-test-" + uuid.uuid4().hex
        script = self.root / (marker + ".sh")
        script.write_text("while :; do sleep 0.2; done\n")
        # Whatever the test does, nothing of it may stay behind on the machine.
        self.addCleanup(subprocess.run, ["pkill", "-KILL", "-f", marker], capture_output=True)
        return marker, f"sh {script}"

    def assert_gone(self, marker):
        deadline = time.monotonic() + 4
        while time.monotonic() < deadline:
            if subprocess.run(["pgrep", "-f", marker], capture_output=True).returncode != 0:
                return
            time.sleep(0.1)
        self.fail("a background child of the command was still running after nizho-shell-run returned")

    def test_read_caps_stdout_and_drops_stderr(self):
        # Prints without end on both streams, like the app that filled the desktop's memory.
        marker, child = self.child()
        start = time.monotonic()
        r = self.run_helper("read", "20", "sh", "-c", f"{child} >&2 & while :; do echo stdout-line; echo stderr-line >&2; done")
        self.assertEqual(len(r.stdout), 8192)
        self.assertEqual(r.stderr, b"")
        self.assertLess(time.monotonic() - start, 15)
        self.assert_gone(marker)

    def test_read_leaves_no_child_after_a_normal_end(self):
        marker, child = self.child()
        start = time.monotonic()
        # The child keeps the output pipe open, as a forgotten background job would.
        r = self.run_helper("read", "20", "sh", "-c", f"{child} & echo done; exit 3")
        self.assertEqual(r.stdout, b"done\n")
        self.assertEqual(r.returncode, 3)
        self.assertLess(time.monotonic() - start, 10)
        self.assert_gone(marker)

    def test_read_leaves_no_child_after_the_time_limit(self):
        marker, child = self.child()
        start = time.monotonic()
        r = self.run_helper("read", "1", "sh", "-c", f"{child} & sleep 30")
        self.assertEqual(r.returncode, 124)
        self.assertLess(time.monotonic() - start, 10)
        self.assert_gone(marker)

    def test_read_stops_a_command_that_hangs(self):
        start = time.monotonic()
        r = self.run_helper("read", "1", "sleep", "30")
        self.assertEqual(r.returncode, 124)
        self.assertLess(time.monotonic() - start, 10)

    def test_bad_calls_are_refused(self):
        for args in ([], ["app"], ["app", "a", "b"], ["cmd"], ["read", "5"], ["read", "soon", "true"], ["run", "x"]):
            r = self.run_helper(*args)
            self.assertEqual(r.returncode, 64, args)
        self.assertEqual(self.started(), [])


def strip_comments(text):
    text = re.sub(r"/\*.*?\*/", "", text, flags=re.S)
    return "\n".join(re.sub(r"(^|\s)//.*$", "", line) for line in text.splitlines())


MODE = re.compile(r'^(app [A-Za-z0-9._-]+$|cmd \S|read [0-9]+ \S)')


LITERAL = r'"(?:[^"\\]|\\.)*"'
# The one command put together from parts: Night light's two fixed ones. The parts are read below.
NIGHT = ("NightLightData.qml", """"read 10 sh -c '" + (target ? onCommand : offCommand) + " && " + applyCommand + "'\"""")


def widget_faults(name, src):
    """What is wrong with the way a file starts programs through RunCommand.qml. src: QML or JavaScript."""
    src = strip_comments(src)
    if name.endswith("/RunCommand.qml"):
        return []
    faults = []
    # Written `RunCommand { id: runner`, as an item of its own: not kept in a property, not under another name.
    for m in re.finditer(r"\bRunCommand\b", src):
        before = re.sub(r"[A-Za-z_]\w*\.$", "", src[:m.start()])
        last = before.rstrip()[-1:]
        own = last not in list(":=(,[?&|+") if "\n" in before[len(before.rstrip()):] else last in list("{};")
        if not own or not re.match(r"RunCommand\s*\{\s*id:\s*runner\b", src[m.start():]):
            faults.append("write it as an item of its own that begins with `id: runner`: " + src[m.start() - 30:m.end() + 30])
    # The old name: a file with an item of its own that is called runner (nizho-dock) is read by the tests above.
    if "RunCommand" not in src and re.search(r"\bid:\s*runner\b", src):
        return faults
    for m in re.finditer(r"\brunner\b", src):
        rest = src[m.end():]
        if re.search(r"\bid:\s*$", src[:m.start()]):
            continue
        call = re.match(r"\.run\(\s*", rest)
        if not call:
            faults.append("runner may only be used as runner.run(...): " + src[m.start() - 30:m.end() + 30])
            continue
        rest = rest[call.end():]
        text = re.match(LITERAL + r"(?=\s*[,)])", rest)
        if text:
            if not re.match(MODE, text.group(0).strip('"')):
                faults.append("must start with app, cmd or read <seconds>: " + text.group(0))
        elif not (name.endswith("/" + NIGHT[0]) and re.match(re.escape(NIGHT[1]) + r"\s*,", rest)):
            faults.append("the command must be one fixed text, with nothing joined to it: " + rest[:70])
    if name.endswith("/" + NIGHT[0]):
        src = src.replace(NIGHT[1], "")
        for part in ("onCommand", "offCommand", "applyCommand"):
            if len(re.findall(r"\b" + part + r"\s*[:=]", src)) != 1 or not re.search(
                    r"readonly property string " + part + r":\s*" + LITERAL + r"(\s*\+\s*" + LITERAL + r")*\s*\n\s*(readonly|function)\b", src):
                faults.append(part + " must be fixed text")
    return faults


class WidgetsTest(unittest.TestCase):
    def files(self):
        found = [p for p in sorted((ROOT / "desktop").rglob("*.qml")) if 'engine: "executable"' in p.read_text()]
        return found

    def test_the_widgets_are_found(self):
        names = {p.relative_to(ROOT / "desktop").parts[0] for p in self.files()}
        for want in ("plasma-quicksettings", "plasma-search", "plasma-brand", "plasma-statuspill"):
            self.assertIn(want, names)

    def test_every_start_goes_through_the_helper(self):
        for path in self.files():
            src = strip_comments(path.read_text())
            name = str(path.relative_to(ROOT))
            self.assertEqual(len(re.findall(r'readonly property string shellRun: "([^"]*)"', src)), 1, name)
            self.assertIn(f'readonly property string shellRun: "{HELPER}"', src, name)
            # The engine may only be given the helper, or the one status command built from it.
            for arg in re.findall(r'\bconnectSource\(\s*([^;\n]*)', src):
                ok = re.match(r'(root\.)?shellRun \+ ', arg) or arg.startswith("statusCommand)")
                self.assertTrue(ok, f"{name}: connectSource({arg} does not start with shellRun")
            # A polled source would start a program again and again with no helper in front.
            for value in re.findall(r'\bconnectedSources:\s*([^\n]*)', src):
                self.assertEqual(value.strip(), "[]", name)
            self.assertNotRegex(src, r'\binterval:\s*\d+\s*\n\s*onNewData', name)

    def test_every_command_names_its_mode(self):
        calls = 0
        for path in self.files():
            src = strip_comments(path.read_text())
            name = str(path.relative_to(ROOT))
            patterns = (
                r'\bshellRun \+ "((?:[^"\\]|\\.)*)"',                       # connectSource(shellRun + "...")
                r'(?<![A-Za-z_])(?:root\.|privacy\.)?run\("((?:[^"\\]|\\.)*)"',   # run("...", cb)
                r'(?<![A-Za-z_])(?:root\.)?launch\("((?:[^"\\]|\\.)*)"',          # launch("...")
            )
            for pattern in patterns:
                for text in re.findall(pattern, src):
                    calls += 1
                    self.assertRegex(text, MODE, f"{name}: {text[:60]!r} must start with app, cmd or read <seconds>")
            # run() and launch() take a literal first (or pass their own `args` on), so the check above sees
            # every command.
            calls_only = re.sub(r'\bfunction \w+\(', 'function(', src)
            for call in re.findall(r'(?<![A-Za-z_.])(?:root\.|privacy\.)?(?:run|launch)\(\s*(?!args\b)([^"\s)])', calls_only):
                self.fail(f"{name}: run()/launch() called with something other than a literal ({call}...)")
        self.assertGreater(calls, 15)

    def test_the_desktop_widgets_run_fixed_commands_only(self):
        # They start programs through the shared RunCommand.qml, so these files have no engine of their own.
        self.assertIn("RunCommand.qml", {p.name for p in self.files()})
        calls = 0
        for path in sorted(p for ext in ("*.qml", "*.js") for p in (ROOT / "desktop").rglob(ext)):
            src = path.read_text()
            self.assertEqual(widget_faults(str(path.relative_to(ROOT)), src), [], path.relative_to(ROOT))
            calls += len(re.findall(r"\brunner\.run\(", strip_comments(src)))
        self.assertGreaterEqual(calls, 2)

    def test_planted_faults_are_found(self):
        fine = """Item {
    Widgets.RunCommand { id: runner }
    onManage: runner.run("app org.nizho.perms", function () {})
}"""
        self.assertEqual(widget_faults("desktop/w/main.qml", fine), [])
        item = "Widgets.RunCommand { id: runner }"
        call = 'runner.run("app org.nizho.perms", function () {})'
        planted = {
            "another name": (item, "Widgets.RunCommand { id: other }"),
            "id not first": (item, "Widgets.RunCommand { visible: false; id: other }"),
            "no id": (item, "Widgets.RunCommand { }"),
            "kept in a property": (item, "property var starter: Widgets.RunCommand { }"),
            "kept in a property, with the id": (item, "property var starter: Widgets.RunCommand { id: runner }"),
            "kept in a property on the next line": (item, "property var starter:\n        Widgets.RunCommand { id: runner }"),
            "made at run time": (item, item + '\n    Component.onCompleted: Qt.createComponent("RunCommand.qml").createObject(this).run("rm x")'),
            "called through another name": (call, "{ var r = runner; r.run(media.title) }"),
            "given away": (call, "start(runner)"),
            "called by its text": (call, 'runner["run"]("sh -c x")'),
            "called later": (call, "[media.title].forEach(runner.run)"),
            "no mode": (call, 'runner.run("nizho-perms", null)'),
            "not a text": (call, "runner.run(media.title, null)"),
            "a song title joined to it": (call, 'runner.run("read 5 sh -c \\"echo " + media.title + "\\"", null)'),
            "a song title in a template": (call, "runner.run(`read 5 echo ${media.title}`, null)"),
            "a text changed on the way": (call, 'runner.run("read 5 echo %1".arg(media.title), null)'),
        }
        for what, (old, new) in planted.items():
            with self.subTest(what):
                self.assertIn(old, fine)
                self.assertNotEqual(widget_faults("desktop/w/main.qml", fine.replace(old, new)), [])
        # Night light joins its own fixed texts: only those, only there.
        path = "desktop/plasma-widgets-common/NightLightData.qml"
        night = (ROOT / path).read_text()
        self.assertEqual(widget_faults(path, night), [])
        self.assertNotEqual(widget_faults("desktop/w/main.qml", night), [])
        for old, new in ((' + applyCommand + "\'"', ' + media.title + "\'"'), ('--key Active false"', '--key Active " + media.title'),
                         ("readonly property string offCommand", "property string offCommand"),
                         ("var target = !night.actual", "var target = !night.actual; onCommand = media.title")):
            with self.subTest(new):
                self.assertIn(old, night)
                self.assertNotEqual(widget_faults(path, night.replace(old, new)), [])

    def test_no_app_is_started_by_its_program_name(self):
        apps = sorted(p.name for p in (ROOT / "nizho-shell").iterdir() if p.is_dir() and p.name.startswith("nizho-"))
        apps += ["nizho-settings-gtk"]
        for path in sorted((ROOT / "desktop").rglob("*.qml")):
            src = strip_comments(path.read_text())
            for text in re.findall(r'"((?:app|cmd|read [0-9]+) (?:[^"\\]|\\.)*)"', src):
                words = text.split()
                if words[0] == "read":
                    # A read may only run tools that answer and end, never one of our windowed apps.
                    used = [w for w in words if w in apps and w != "nizho-privacy-tray"]
                    self.assertEqual(used, [], f"{path.name}: {text[:60]!r} starts an app with read")



class CeilingTest(unittest.TestCase):
    """The plasmashell memory ceiling: absolute sizes, well above measured normal use."""

    def test_drop_in(self):
        text = (ROOT / "system" / "systemd" / "plasmashell" / "50-nizho-memory.conf").read_text()
        keys = dict(line.split("=", 1) for line in text.splitlines() if "=" in line and not line.startswith("#"))
        self.assertEqual(set(keys), {"MemoryMax", "MemorySwapMax", "OOMPolicy"})
        self.assertRegex(keys["MemoryMax"], r"^[0-9]+G$")
        # 650 MB was the highest normal peak measured; keep at least three times that.
        self.assertGreaterEqual(int(keys["MemoryMax"][:-1]), 2)
        self.assertRegex(keys["MemorySwapMax"], r"^[0-9]+[MG]$")
        self.assertEqual(keys["OOMPolicy"], "stop")
        self.assertIn("[Service]", text)

    def test_installed_for_the_user_unit(self):
        self.assertIn(
            "COPY system/systemd/plasmashell/50-nizho-memory.conf "
            "/usr/lib/systemd/user/plasma-plasmashell.service.d/50-nizho-memory.conf",
            (ROOT / "Containerfile").read_text(),
        )
        self.assertIn("COPY system/nizho-shell-run /usr/libexec/nizho-shell-run", (ROOT / "Containerfile").read_text())


if __name__ == "__main__":
    unittest.main()
