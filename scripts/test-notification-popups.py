#!/usr/bin/env python3
"""Checks that notification pop-ups still appear with KDE's notifications entry hidden the way the menu's
layout will hide it (kept in the tray's extraItems, listed in disabledStatusNotifiers), across two cold
starts of plasmashell with that setting already saved. A control run without the entry shows no pop-up, so the
check can tell the difference.

It starts a hidden Plasma session with its own HOME, runtime folder and D-Bus (never the user's), and stops
only what it started. It needs kwin_wayland and plasmashell; without them it says so and passes, as in CI.

    python3 -I scripts/test-notification-popups.py
"""
import os
import shutil
import signal
import subprocess
import sys
import tempfile
import time
from pathlib import Path

NEEDS = ("dbus-daemon", "kwin_wayland", "plasmashell", "qdbus6", "notify-send", "busctl")
ITEM = "org.kde.plasma.notifications"
ACTIVITIES = next((p for p in ("/usr/libexec/kactivitymanagerd", "/usr/lib/kactivitymanagerd") if os.path.exists(p)),
                  "/usr/libexec/kactivitymanagerd")
LAYOUT = """panels().forEach(function (p) { p.remove() });
var bar = new Panel; bar.location = 'top';
var tray = bar.addWidget('org.kde.plasma.systemtray');
var id = tray.readConfig('SystrayContainmentId', '');
var box = id !== '' ? desktopById(id) : tray;
box.currentConfigGroup = ['General'];
box.writeConfig('knownItems', ['%s']);
box.writeConfig('extraItems', %s);
box.writeConfig('disabledStatusNotifiers', ['%s']);
print('ok')"""
COUNT = "print('POPUPS', '%s', workspace.windowList().filter(function (w) { return w.notification || w.criticalNotification }).length)"


class Session:
    def __init__(self, root):
        self.root, self.procs, self.shell = root, [], None
        home, run = root / "home", root / "run"
        home.mkdir()
        run.mkdir(mode=0o700)
        # Plasma's desktop does not come up without the activities service.
        (root / "services").mkdir()
        (root / "services" / "activities.service").write_text(
            "[D-BUS Service]\nName=org.kde.ActivityManager\n"
            f"Exec=/usr/bin/env QT_QPA_PLATFORM=offscreen {ACTIVITIES}\n")
        (root / "bus.conf").write_text(
            '<busconfig><type>session</type><listen>unix:tmpdir=/tmp</listen>'
            f'<servicedir>{root}/services</servicedir>'
            '<policy context="default"><allow send_destination="*" eavesdrop="true"/><allow eavesdrop="true"/>'
            '<allow own="*"/></policy></busconfig>')
        self.env = {"PATH": "/usr/bin", "HOME": str(home), "XDG_RUNTIME_DIR": str(run), "LANG": "C.UTF-8",
                    "XDG_DATA_DIRS": "/usr/share", "XDG_MENU_PREFIX": "plasma-", "XDG_CURRENT_DESKTOP": "KDE", "KDE_SESSION_VERSION": "6",
                    "KDE_FULL_SESSION": "true", "LIBGL_ALWAYS_SOFTWARE": "1", "QT_FORCE_STDERR_LOGGING": "1",
                    "QT_LOGGING_RULES": "kwin_scripting*=true;js=true"}

    def spawn(self, name, args, **extra):
        with open(self.root / f"{name}.log", "a") as log:
            p = subprocess.Popen(args, env=dict(self.env, **extra), stdout=log, stderr=log, start_new_session=True)
        self.procs.append(p)
        return p

    def cmd(self, *args):
        return subprocess.run(args, env=self.env, capture_output=True, text=True, timeout=20).stdout.strip()

    def wait(self, ok, what, seconds=60):
        end = time.time() + seconds
        while time.time() < end:
            if ok():
                return
            time.sleep(0.3)
        raise RuntimeError("no " + what)

    def start(self):
        bus = subprocess.Popen(["dbus-daemon", f"--config-file={self.root}/bus.conf", "--nofork", "--print-address=1"],
                               env=self.env, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True,
                               start_new_session=True)
        self.procs.append(bus)
        address = bus.stdout.readline().strip()
        if not address or "/run/user" in address:
            raise RuntimeError("the private bus did not start")
        self.env.update(DBUS_SESSION_BUS_ADDRESS=address, DBUS_SYSTEM_BUS_ADDRESS=address)
        self.spawn("kwin", ["kwin_wayland", "--virtual", "--no-lockscreen", "--no-global-shortcuts",
                            "--socket", "wayland-test"], KWIN_COMPOSE="O2")
        self.wait(lambda: (self.root / "run" / "wayland-test").exists(), "kwin")
        self.env.update(WAYLAND_DISPLAY="wayland-test", QT_QPA_PLATFORM="wayland")

    def evaluate(self, script):
        return self.cmd("qdbus6", "org.kde.plasmashell", "/PlasmaShell", "org.kde.PlasmaShell.evaluateScript", script)

    def stop(self, process):
        try:
            os.killpg(process.pid, signal.SIGTERM)
            process.wait(10)
        except ProcessLookupError:
            pass
        except subprocess.TimeoutExpired:
            os.killpg(process.pid, signal.SIGKILL)
            process.wait()
        if process in self.procs:
            self.procs.remove(process)

    def cold_start(self):
        if self.shell:
            self.stop(self.shell)
        self.shell = self.spawn("plasma", ["plasmashell", "--no-respawn"])
        self.wait(lambda: self.evaluate("print(1)") == "1", "plasmashell")
        time.sleep(4)

    def popups(self, tag):
        """Sends a made-up notification and counts the pop-up windows KWin then has."""
        subprocess.run(["notify-send", "-t", "8000", "-a", "Calls", tag, "A made-up line of text"], env=self.env,
                       capture_output=True, timeout=10)
        time.sleep(2.5)
        script = self.root / f"{tag}.js"
        script.write_text(COUNT % tag)
        self.cmd("qdbus6", "org.kde.KWin", "/Scripting", "org.kde.kwin.Scripting.loadScript", str(script), tag)
        self.cmd("qdbus6", "org.kde.KWin", "/Scripting", "org.kde.kwin.Scripting.start")
        found = []

        def seen():
            for line in (self.root / "kwin.log").read_text(errors="replace").splitlines():
                words = line.split()
                if "POPUPS" in words and tag in words:
                    found.append(int(words[-1]))
                    return True
            return False

        self.wait(seen, "answer from KWin", 10)
        return found[0]

    def close(self):
        for p in reversed(list(self.procs)):
            self.stop(p)


def run(with_entry):
    """Pop-up counts after two cold starts that find the setting on disk."""
    root = Path(tempfile.mkdtemp(prefix="nz-popups-", dir="/tmp"))
    session = Session(root)
    try:
        session.start()
        session.cold_start()
        session.evaluate(LAYOUT % (ITEM, f"['{ITEM}']" if with_entry else "[]", ITEM))
        time.sleep(3)
        counts = []
        for n in (1, 2):
            session.cold_start()
            counts.append(session.popups(f"start{n}"))
        return counts
    finally:
        session.close()
        shutil.rmtree(root, ignore_errors=True)


def main():
    missing = [tool for tool in NEEDS if not shutil.which(tool)]
    if missing:
        print("SKIP: needs " + ", ".join(missing))
        return 0
    kept, control = run(True), run(False)
    print("pop-ups with the entry hidden:", kept, "- without the entry:", control)
    ok = all(n >= 1 for n in kept) and all(n == 0 for n in control)
    print("OK" if ok else "FAIL")
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main())
