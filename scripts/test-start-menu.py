#!/usr/bin/env python3
"""What nizho-grub-theme does to /boot, with made-up folders, offline and unprivileged.

    python3 -I scripts/test-start-menu.py

A computer that does not start is the worst this program could cause. So: every write is a whole file or
none, wherever the power goes; kernel, initrd and options never change; without room, with damaged files or
with files it does not know it leaves the menu that is there. GRUB itself is not started here.
"""
import contextlib
import errno
import fcntl
import importlib.machinery
import importlib.util
import io
import os
import shutil
import signal
import sys
import tempfile
import time
import types
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
FOLDER = ROOT / "desktop" / "grub-theme-nizho"
sys.dont_write_bytecode = True
loader = importlib.machinery.SourceFileLoader("nizho_grub_theme", str(FOLDER / "nizho-grub-theme"))
tool = importlib.util.module_from_spec(importlib.util.spec_from_loader("nizho_grub_theme", loader))
loader.exec_module(tool)

PICTURES = {"nizho", "nizho-previous", "nizho-newer", "nizho-other", "windows", "efi", "os"}
OLD, NEW = "a" * 64, "b" * 64
OLD_MENU = 'set timeout=5\nif [ -f "$prefix/themes/nizho/theme.txt" ]; then\n  set theme="$prefix/themes/nizho/theme.txt"\nfi\n'
FIRMWARE = "        menuentry 'UEFI Firmware Settings' $menuentry_id_option 'uefi-firmware' {\n                fwsetup\n        }\n"
WINDOWS = """# Added by the Nizho installer: Windows, when its boot manager is on any disk.
if search --no-floppy --file --set=windows /EFI/Microsoft/Boot/bootmgfw.efi; then
  menuentry 'Windows' --class windows --class os {
    set root=$windows
    chainloader /EFI/Microsoft/Boot/bootmgfw.efi
  }
fi
"""


class PowerCut(BaseException):
    pass


class Computer:
    """A /boot as ostree and bootupd leave it, with an older Nizho's theme, and the folders the program reads."""

    def __init__(self, top, order=(NEW, OLD), names=("Nizho 1.0 (ostree:0)", "Nizho 0.9 (Developer Preview 1) (ostree:1)")):
        self.top = Path(top)
        self.boot, self.sys, self.src, self.dropins, self.drm = (self.top / d for d in ("boot", "sysroot", "src", "configs.d", "drm"))
        self.dates = {OLD: (2026, 12, 1, 0, 0, 0), NEW: (2026, 12, 27, 0, 0, 0)}
        for commit, version in ((OLD, "0.9"), (NEW, "1.0")):
            self.put(self.sys / f"ostree/deploy/default/deploy/{commit}.0/usr/lib/nizho-release", version + "\n")
        self.entries(order, names)
        for size in ("720", "1080", "1440"):
            for f in ("background.png", "on_c.png", "theme-2.txt", *(f"icons/{c}.png" for c in PICTURES)):
                self.put(self.src / size / f, f"{size} {f}" * 50)
        for f in ("12_nizho_menu.cfg", "41_custom.cfg"):
            self.put(self.dropins / f, (FOLDER / f).read_text())
        self.put(self.boot / "grub2/themes/nizho/theme.txt", "the older theme")
        self.put(self.boot / "grub2/grub.cfg", "set pager=1\n" + "".join(tool.block(n, b) for n, b in (
            ("10_blscfg.cfg", "blscfg\n"), ("12_nizho_menu.cfg", OLD_MENU), ("30_uefi-firmware.cfg", FIRMWARE),
            ("41_custom.cfg", "if [ -f $prefix/custom.cfg ]; then\n  source $prefix/custom.cfg\nfi\n"))))
        self.put(self.boot / "grub2/custom.cfg", WINDOWS)
        self.screen("1920x1080")

    @staticmethod
    def put(path, text):
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text)

    def entries(self, order, names, turn=0):
        """What ostree does: a new folder with new files, then the link is switched over."""
        d = self.boot / f"loader.{turn}"
        shutil.rmtree(d, ignore_errors=True)
        for i, (commit, name) in enumerate(zip(order, names)):
            link = self.sys / f"ostree/boot.{turn}/default/{commit[:8]}/0"
            link.parent.mkdir(parents=True, exist_ok=True)
            if not link.is_symlink():
                link.symlink_to(f"../../../deploy/default/deploy/{commit}.0")
            n = len(order) - i
            self.put(d / f"entries/ostree-{n}.conf", f"title {name}\nversion {n}\noptions root=UUID=1 rw quiet ostree=/ostree/boot.{turn}/default/{commit[:8]}/0\n"
                     f"linux /ostree/default-{commit[:8]}/vmlinuz\ninitrd /ostree/default-{commit[:8]}/initramfs.img\n")
        link = self.boot / "loader"
        if link.is_symlink():
            link.unlink()
        link.symlink_to(f"loader.{turn}")

    def screen(self, mode, name="card1-eDP-1", status="connected"):
        self.put(self.drm / name / "status", status + "\n")
        self.put(self.drm / name / "modes", mode + "\n")

    def run(self, **how):
        out = io.StringIO()
        kept, tool.built = tool.built, lambda repo, commit: self.dates.get(commit)
        try:
            with contextlib.redirect_stdout(out):
                code = tool.main(*map(str, (self.boot, self.sys, self.src, self.dropins, self.drm)), lock=str(self.top / "lock"), **how)
        finally:
            tool.built = kept
        self.said = out.getvalue()
        return code

    def entry(self, n):
        return dict(line.split(" ", 1) for line in (self.boot / f"loader/entries/ostree-{n}.conf").read_text().splitlines())

    def lines(self):
        return [(e["title"], e.get("grub_class")) for e in (self.entry(n) for n in (2, 1))]

    def cfg(self, name="grub.cfg"):
        return (self.boot / "grub2" / name).read_text()

    def theme(self):
        return tool.tree(self.boot / "grub2/themes/nizho-start")

    def state(self):
        out = {}
        for folder, dirs, files in os.walk(self.boot):
            for f in files + [d for d in dirs if os.path.islink(os.path.join(folder, d))]:
                p = Path(folder, f)
                out[str(p.relative_to(self.boot))] = os.readlink(p) if p.is_symlink() else p.read_bytes()
        return out


class StartMenu(unittest.TestCase):
    def setUp(self):
        t = tempfile.TemporaryDirectory()
        self.addCleanup(t.cleanup)
        self.top = t.name
        self.settled = []
        self.settle, tool.settle = tool.settle, self.settled.append     # needs root; ostree does the same
        self.addCleanup(setattr, tool, "settle", self.settle)
        self.pc = Computer(t.name)

    def patch(self, where, name, new):
        kept = getattr(where, name)
        setattr(where, name, new)
        self.addCleanup(setattr, where, name, kept)
        return kept

    def test_an_update_gets_its_theme_names_and_pictures(self):
        before = {n: self.pc.entry(n) for n in (1, 2)}
        self.assertEqual(self.pc.run(), 0, self.pc.said)
        self.assertEqual(self.pc.lines(), [("Nizho 1.0", "nizho"), ("Nizho 0.9, previous version", "nizho-previous")])
        for n in (1, 2):
            self.assertEqual({**self.pc.entry(n), "title": 0, "grub_class": 0}, {**before[n], "title": 0, "grub_class": 0})
        self.assertEqual(self.pc.theme(), tool.tree(self.pc.src / "1080"))
        self.assertIn("themes/nizho-start", self.pc.cfg())
        self.assertIn("'UEFI Firmware Settings' --class efi $menuentry_id_option 'uefi-firmware' {", self.pc.cfg())
        self.assertFalse((self.pc.boot / "grub2/themes/nizho").exists(), "the older theme is not used any more")
        self.assertEqual(set(self.settled), {str(self.pc.boot)})

    def test_a_second_run_changes_nothing(self):
        self.pc.run()
        self.settled.clear()
        before = self.pc.state()
        times = {p: p.stat().st_mtime_ns for p in self.pc.boot.rglob("*") if p.is_file()}
        self.assertEqual(self.pc.run(), 0)
        self.assertEqual(self.pc.state(), before)
        self.assertEqual({p: p.stat().st_mtime_ns for p in times}, times)
        self.assertEqual(self.settled, [])

    def test_ostree_writes_the_entries_again(self):
        # An update: new files without a class, or with the class the version had before.
        self.pc.run()
        self.pc.entries((NEW, OLD), ("Nizho 1.0 (ostree:0)", "Nizho 0.9 (ostree:1)"), turn=1)
        stale = self.pc.boot / "loader/entries/ostree-1.conf"
        stale.write_text(stale.read_text() + "grub_class nizho\n")
        self.pc.run()
        self.assertEqual(self.pc.lines(), [("Nizho 1.0", "nizho"), ("Nizho 0.9, previous version", "nizho-previous")])
        self.assertEqual(stale.read_text().count("grub_class"), 1)

    def test_after_going_back_the_newer_version_is_not_called_previous(self):
        self.pc.run()
        self.pc.entries((OLD, NEW), ("Nizho 0.9 (ostree:0)", "Nizho 1.0 (ostree:1)"), turn=1)
        self.pc.run()
        self.assertEqual(self.pc.lines(), [("Nizho 0.9", "nizho"), ("Nizho 1.0, newer version", "nizho-newer")])

    def test_the_mark_goes_when_ostree_writes_and_comes_back_last(self):
        # GRUB uses the pictures only with this mark: see 12_nizho_menu.cfg.
        mark = self.pc.boot / "loader/entries/nizho-named"
        self.assertFalse(mark.exists())
        order, real = [], os.replace
        self.patch(tool.os, "replace", lambda a, b: (order.append(os.path.basename(b)), real(a, b)))
        self.pc.run()
        self.assertTrue(mark.exists())
        named = [n for n in order if n.endswith(".conf") or n == mark.name]
        self.assertEqual((len(named), named[-1]), (3, mark.name))
        self.pc.entries((OLD, NEW), ("Nizho 0.9 (ostree:0)", "Nizho 1.0 (ostree:1)"), turn=1)
        self.assertFalse(mark.exists())
        path = self.pc.boot / "loader/entries/ostree-1.conf"
        text = path.read_text()
        path.write_text(text.replace("linux ", "linus "))
        self.pc.run()
        self.assertFalse(mark.exists(), "one line has no name: no pictures")
        path.write_text(text)
        self.pc.run()
        self.assertTrue(mark.exists())
        self.assertIn('if [ ! -s "($root)/loader/entries/nizho-named" ]; then set nizho_whole=n; fi', self.pc.cfg())

    def test_when_the_age_is_not_known_the_words_are_true_either_way(self):
        for dates in ({}, {OLD: (1,), NEW: (1,)}, {NEW: (2,)}):
            with self.subTest(dates=dates):
                self.pc.dates = dates
                self.pc.run()
                self.assertEqual(self.pc.lines()[1], ("Nizho 0.9, another version", "nizho-other"))

    def test_another_system_in_the_older_version(self):
        root = self.pc.sys / f"ostree/deploy/default/deploy/{OLD}.0/usr/lib"
        (root / "nizho-release").unlink()
        (root / "os-release").write_text('NAME="ArkaOS"\nVERSION_ID=44\n')
        self.pc.run()
        self.assertEqual(self.pc.lines()[1], ("ArkaOS 44, previous version", "nizho-previous"))

    def test_entries_it_does_not_understand_stay_as_they_are(self):
        path = self.pc.boot / "loader/entries/ostree-2.conf"
        for text in ("title x\ntitle y\noptions ostree=/ostree/boot.0/default/bbbbbbbb/0\nlinux /x\n",
                     "title x\noptions ostree=/ostree/boot.0/default/bbbbbbbb/0\n",
                     "title x\noptions ostree=/ostree/boot.0/default/nowhere/0\nlinux /x\n"):
            path.write_text(text)
            self.pc.run()
            self.assertEqual(path.read_text(), text)
        (self.pc.sys / f"ostree/deploy/default/deploy/{OLD}.0/usr/lib/nizho-release").write_text("1.0\noptions init=/bin/sh\n")
        before = (self.pc.boot / "loader/entries/ostree-1.conf").read_text()
        self.pc.run()
        self.assertEqual((self.pc.boot / "loader/entries/ostree-1.conf").read_text(), before)

    def test_every_other_byte_of_an_entry_stays(self):
        # Python's splitlines() cuts at all of these, GRUB and ostree only at a newline.
        path = self.pc.boot / "loader/entries/ostree-2.conf"
        text = path.read_bytes()
        for odd in ("\f", "\v", "\x1c", "\x1d", "\x1e", "\x85", "\u2028", "\u2029", "\r", "\t", "\u00a0"):
            for data in (text.replace(b"rw quiet", f"rw a=1{odd}title b{odd}grub_class c quiet".encode()),
                         text.replace(b"/vmlinuz", f"/vm{odd}linuz".encode()), text.rstrip(b"\n")):
                with self.subTest(odd=odd, data=data):
                    path.write_bytes(data)
                    self.pc.run()
                    self.assertEqual(path.read_bytes(), data.replace(b"title Nizho 1.0 (ostree:0)", b"title Nizho 1.0\ngrub_class nizho", 1))

    def test_an_entry_that_is_not_utf8_stays_as_it_is(self):
        ours, theirs = (self.pc.boot / "loader/entries" / n for n in ("ostree-1.conf", "mine.conf"))
        theirs.write_bytes(b"title Caf\xe9\nlinux /k\noptions x\n")
        self.assertEqual(self.pc.run(), 0, self.pc.said)
        self.assertEqual(theirs.read_bytes(), b"title Caf\xe9\nlinux /k\noptions x\n")
        self.assertTrue((self.pc.boot / "loader/entries/nizho-named").exists(), "all of Nizho's lines have their names")
        data = ours.read_bytes().replace(b"quiet", b"quiet a=\xff")
        ours.write_bytes(data)
        self.assertEqual(self.pc.run(), 0, self.pc.said)
        self.assertEqual(ours.read_bytes(), data)
        self.assertFalse((self.pc.boot / "loader/entries/nizho-named").exists(), "one line without its name: no pictures")
        self.assertEqual(self.pc.entry(2)["title"], "Nizho 1.0")

    def test_two_runs_at_once(self):
        before = self.pc.state()
        with open(self.pc.top / "lock", "wb") as other:
            fcntl.flock(other, fcntl.LOCK_EX)
            start = time.monotonic()
            self.assertEqual(self.pc.run(wait=0.3), 0, "a start does not fail for this")
            self.assertLess(time.monotonic() - start, 2)
            self.assertIn("another run is still busy", self.pc.said)
            self.assertEqual(self.pc.state(), before)
        self.assertEqual(self.pc.run(wait=0), 0)
        self.assertNotEqual(self.pc.state(), before, "the lock is free again")
        with tool.alone(str(self.pc.top / "no such folder/lock")):
            pass        # no /run: no lock, but it runs

    def frozen(self, die):
        """What settle() asks of the file system: (call, first process or second). With `die` it is killed while frozen."""
        log = self.pc.top / "calls"
        log.write_text("")
        child = os.fork()
        if child == 0:
            me = os.getpid()

            def ioctl(fd, call, arg):
                with open(log, "a") as f:
                    f.write(f"{'freeze' if call == tool.FIFREEZE else 'thaw'} {'first' if os.getpid() == me else 'second'}\n")
                if die and call == tool.FIFREEZE:
                    os.kill(me, signal.SIGKILL)
            tool.fcntl.ioctl = ioctl
            self.settle(str(self.pc.boot))
            os._exit(0)
        status = os.waitpid(child, 0)[1]
        end = time.monotonic() + 5
        while "thaw" not in log.read_text() and time.monotonic() < end:
            time.sleep(0.02)
        return status, log.read_text().splitlines()

    def test_boot_never_stays_frozen(self):
        self.assertEqual(self.frozen(die=False), (0, ["freeze first", "thaw first"]))
        self.assertEqual(self.frozen(die=True), (signal.SIGKILL, ["freeze first", "thaw second"]))
        # systemd kills both processes: then the unit thaws.
        for unit in ("nizho-start-menu-names.service", "nizho-grub-theme.service"):
            self.assertIn("ExecStopPost=-/bin/sh -c '[ \"$SERVICE_RESULT\" = success ] || fsfreeze --unfreeze /boot'\n", (FOLDER / unit).read_text())

    def test_someone_elses_entry_gets_a_class_and_nothing_more(self):
        path, text = self.pc.boot / "loader/entries/mine.conf", "title My kernel\nlinux /k\noptions x\n"
        path.write_text(text)
        self.pc.run()
        self.assertEqual(path.read_text(), text + "grub_class os\n")

    def test_windows_is_named_and_other_systems_keep_their_names(self):
        more = "menuentry \"Fedora Linux 44\" --class fedora {\n  linux /f\n}\nmenuentry 'Plain' {\n  linux /p\n}\nsubmenu 'More' {\n  menuentry 'Deep' {\n    linux /d\n  }\n}\n"
        (self.pc.boot / "grub2/custom.cfg").write_text(WINDOWS + more)
        self.pc.run()
        text = self.pc.cfg("custom.cfg")
        self.assertEqual(text, WINDOWS.replace("'Windows' -", "'Windows Boot Manager' -") + more.replace("--class fedora {", "--class fedora --class os {")
                         .replace("'Plain' {", "'Plain' --class os {").replace("'More' {", "'More' --class os {").replace("'Deep' {", "'Deep' --class os {"))
        self.assertIn('set nizho_lines="${nizho_lines}iii"\n', self.pc.cfg(), "three more lines on the first page")

    def test_too_little_room_leaves_the_menu_that_is_there(self):
        before = self.pc.cfg(), tool.tree(self.pc.boot / "grub2/themes/nizho")
        self.patch(tool.os, "statvfs", lambda path: types.SimpleNamespace(f_bavail=4000, f_frsize=4096))
        self.assertEqual(self.pc.run(), 0)
        self.assertIn("too little space", self.pc.said)
        self.assertEqual((self.pc.cfg(), tool.tree(self.pc.boot / "grub2/themes/nizho")), before)
        self.assertFalse((self.pc.boot / "grub2/themes/nizho-start").exists())
        self.assertEqual(self.pc.lines()[0], ("Nizho 1.0", "nizho"), "the names still fit")

    def test_a_drive_that_fills_up_on_the_way(self):
        real, start = os.fsync, self.pc.state()
        self.pc.run()
        self.done = self.pc.state()
        for n in range(1, 40):
            with self.subTest(write=n), tempfile.TemporaryDirectory() as top:
                pc, count = Computer(top), [0]

                def full(fd):
                    count[0] += 1
                    if count[0] >= n:
                        raise OSError(errno.ENOSPC, "No space left on device")
                    real(fd)
                tool.os.fsync = full
                try:
                    pc.run()
                finally:
                    tool.os.fsync = real
                self.whole(pc, start)
                self.assertFalse([p for p in (pc.boot / "loader/entries").iterdir() if p.suffix != ".conf" and p.name != "nizho-named"], "leftovers")

    def whole(self, pc, start):
        """What GRUB would find now: old files or new ones, all complete, and never the new block without its theme."""
        for name, data in pc.state().items():
            if name.endswith(tool.TMP) or "/themes/" in name:
                continue
            self.assertIn(data, (start.get(name), self.done.get(name)) if hasattr(self, "done") else (data,), name)
        if (pc.boot / "loader/entries/nizho-named").exists():
            self.assertEqual(pc.lines()[0][1], "nizho")
            self.assertEqual(pc.lines()[1][1], "nizho-previous")
        if "themes/nizho-start" in pc.cfg():
            self.assertEqual(pc.theme(), tool.tree(pc.src / "1080"))
        else:
            self.assertTrue((pc.boot / "grub2/themes/nizho/theme.txt").exists(), "the old block needs the old theme")
        link = pc.boot / "grub2/themes/nizho-start"
        if link.is_symlink():
            self.assertEqual(pc.theme(), tool.tree(pc.src / "1080"), "the link leads to half a theme")

    def test_the_power_may_go_at_any_step(self):
        start = self.pc.state()
        self.pc.run()
        self.done = self.pc.state()
        steps = 0
        for call in ("replace", "fsync", "symlink", "makedirs"):
            real = getattr(os, call)
            for n in range(1, 60):
                with self.subTest(call=call, n=n), tempfile.TemporaryDirectory() as top:
                    pc, count = Computer(top), [0]

                    def cut(*args, **kw):
                        count[0] += 1
                        if count[0] == n:
                            raise PowerCut
                        return real(*args, **kw)
                    setattr(tool.os, call, cut)
                    try:
                        pc.run()
                        ended = True
                    except PowerCut:
                        ended = False
                    finally:
                        setattr(tool.os, call, real)
                    self.whole(pc, start)
                    pc.run()        # the next start
                    self.assertEqual(pc.state(), self.done)
                if ended:
                    break
                steps += 1
        self.assertGreater(steps, 40)

    def test_damaged_and_missing_files_are_put_back(self):
        self.pc.run()
        want, link = self.pc.state(), self.pc.boot / "grub2/themes/nizho-start"
        (link / "icons/nizho.png").write_text("dam")
        (link / "on_c.png").unlink()
        shutil.rmtree(link / "icons")
        self.pc.run()
        self.assertEqual(self.pc.state(), want)
        for f in link.resolve().rglob("*.png"):
            f.write_bytes(b"")
        link.unlink()
        self.pc.run()
        self.assertEqual(self.pc.state(), want)

    def test_an_older_nizho_puts_its_menu_back_and_a_newer_one_ours(self):
        self.pc.run()
        want = self.pc.state()
        # What the older version's program does: its files in themes/nizho, its text in our block.
        self.pc.put(self.pc.boot / "grub2/themes/nizho/theme.txt", "the older theme")
        cfg = self.pc.boot / "grub2/grub.cfg"
        cfg.write_text(cfg.read_text().replace(tool.find_block(cfg.read_text(), "12_nizho_menu.cfg"), tool.block("12_nizho_menu.cfg", OLD_MENU)))
        self.assertEqual(self.pc.run(), 0)
        self.assertEqual(self.pc.state(), want)

    def test_the_set_follows_the_screen_and_stays_when_none_can_be_read(self):
        self.pc.screen("2560x1600")
        self.pc.screen("1366x768", "card1-DP-1")
        self.pc.run()
        self.assertEqual(self.pc.theme(), tool.tree(self.pc.src / "1440"))
        self.assertIn("  set gfxmode=2560x1600,2560x1440,3840x2160\n", self.pc.cfg())
        shutil.rmtree(self.pc.drm)
        before = self.pc.state()
        self.pc.run()
        self.assertEqual(self.pc.state(), before)
        self.pc.screen("1920x1080", "card1-HDMI-A-1")
        self.pc.run()
        self.assertEqual(self.pc.theme(), tool.tree(self.pc.src / "1080"))
        self.assertEqual(len([d for d in (self.pc.boot / "grub2/themes").iterdir() if not d.is_symlink()]), 1, "only one set in /boot")
        with tempfile.TemporaryDirectory() as top:
            pc = Computer(top)
            shutil.rmtree(pc.drm)
            pc.run()
            self.assertEqual(pc.theme(), tool.tree(pc.src / "1080"), "no screen known: the middle set")

    def test_a_file_grub_would_not_accept_is_not_used(self):
        if not (shutil.which("grub2-script-check") or shutil.which("grub-script-check")):
            self.skipTest("no grub-script-check here")
        self.pc.put(self.pc.dropins / "12_nizho_menu.cfg", "if [ 1 ]; then\n")
        before = self.pc.cfg()
        self.pc.run()
        self.assertEqual(self.pc.cfg(), before)

    def test_the_build_time_is_read_from_ostree(self):
        bin_ = Path(self.top, "bin")
        self.pc.put(bin_ / "ostree", '#!/bin/sh\necho "commit $3"\necho "Date:  2026-12-27 10:00:01 +0000"\n')
        (bin_ / "ostree").chmod(0o755)
        kept = os.environ["PATH"]
        self.addCleanup(os.environ.__setitem__, "PATH", kept)
        os.environ["PATH"] = f"{bin_}:{kept}"
        self.assertEqual(tool.built("/repo", NEW), (2026, 12, 27, 10, 0, 1))
        self.pc.put(bin_ / "ostree", "#!/bin/sh\nexit 1\n")
        self.assertIsNone(tool.built("/repo", NEW))

    def test_the_names_are_put_right_after_ostree_at_shutdown(self):
        unit = (FOLDER / "nizho-start-menu-names.service").read_text()
        for line in ("Before=ostree-finalize-staged.service final.target", "Conflicts=final.target", "DefaultDependencies=no", "RemainAfterExit=yes", "TimeoutStopSec=30s"):
            self.assertIn(line + "\n", unit)
        self.assertRegex(unit, r"ExecStop=.*exec /usr/libexec/nizho-grub-theme'")
        self.assertNotIn("ExecStart", unit)     # nothing to do while the computer starts
        self.assertIn("TimeoutStartSec=60s\n", (FOLDER / "nizho-grub-theme.service").read_text())
        self.assertIn("RUN command -v grub2-script-check && command -v fsfreeze && \\\n    systemctl enable nizho-grub-theme.service nizho-start-menu-names.service",
                      (ROOT / "Containerfile").read_text())


if __name__ == "__main__":
    unittest.main()
