#!/usr/bin/env python3
"""The start after GRUB gave up on a version, with the power cut at every point; never touches the real /boot.

After three starts that were cut off, GRUB's rule (08_greenboot in grub.cfg, copied below) starts the second
line, the version before. In that start greenboot swaps the two lines (`bootc rollback`) and only after its
checks clears boot_counter=-1. A cut in between left "the version before is line 1, and GRUB takes line 2": the
failed version, at every start (VM, 30 Dec 2026). No order of the two writes is right at every moment: GRUB
cannot see the swap. So system/nizho-fallback-guard gives GRUB a number of tries for line 1 first.

Real here: nizho-stale-trigger-check, nizho-fallback-guard and the red.d script, against a grub2-editenv and a
bootc that work on files. Modelled here: GRUB's rule, and the order of writes of greenboot-rs 0.16.6 (what
Fedora 44 has since 27 Nov 2026; which one is in our image was not looked up), read from its source
(health_check in main.rs, set_boot_status in grub.rs): it calls `bootc rollback` whenever the recorded id is not
the running version, also when the running version is line 1. "Cut after n" lets the first n writes of a start
reach the disk and drops every later one.
Not modelled: when a write is readable by GRUB. /boot is XFS and GRUB does not replay its log, so after a cut
GRUB can read an older grubenv than the last one written; `sync -f` forces the log only. By reading (bootc's
source and the VM's log), bootc freezes and thaws /boot just before the swap is complete, which puts the
guard's write where GRUB reads it; no cut has shown that yet. Not modelled either: grub2-editenv emptying the
file before it writes, bootc and greenboot themselves. Only a VM run with real cuts shows those.

    python3 -I scripts/test-fallback-cuts.py
"""
import itertools
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
STALE = ROOT / "system/nizho-stale-trigger-check"
GUARD = ROOT / "system/nizho-fallback-guard"
RED = ROOT / "system/greenboot/red.d/20_nizho_update_bad.sh"
DROP_IN = ROOT / "system/systemd/greenboot-healthcheck.service.d/10-nizho-stale-trigger.conf"
NEW, OLD = "sha256:new", "sha256:old"
ID = "greenboot_next_deployment_id"

# One write to the disk: counted, and dropped once the power is off. Used by the fake commands and by the model.
WRITE = r'''
import sys
from pathlib import Path
d = Path(sys.argv[1])
def env():
    return dict(l.split("=", 1) for l in (d / "grubenv").read_text().splitlines() if "=" in l)
def write(change):
    if (d / "off").exists():
        return
    change()
    n = int((d / "writes").read_text()) + 1
    (d / "writes").write_text(str(n))
    cut = (d / "cut").read_text().strip()
    if cut != "" and n >= int(cut):
        (d / "off").touch()
def save(e):
    (d / "grubenv").write_text("".join(f"{k}={v}\n" for k, v in e.items()))
def edit(sets, unsets):
    def change():
        e = env(); e.update(sets)
        for k in unsets: e.pop(k, None)
        save(e)
    write(change)
def swap():
    def change():
        a, b = (d / "order").read_text().split()
        (d / "order").write_text(f"{b} {a}\n")
    write(change)
'''
EDITENV = '''#!/usr/bin/env python3
import os, sys
sys.argv[1:1] = [os.environ["FAKE_DIR"]]
exec(open(os.environ["FAKE_DIR"] + "/write.py").read())
a = sys.argv[2:]
if a == ["list"]:
    print("".join(f"{k}={v}\\n" for k, v in env().items()), end="")
elif a[:2] == ["-", "set"]:
    edit(dict(x.split("=", 1) for x in a[2:]), [])
elif a[:2] == ["-", "unset"]:
    edit({}, a[2:])
else:
    sys.exit(2)
'''
BOOTC = '''#!/bin/sh
[ "$*" = "status --json" ] || exit 2
booted=$(cat "$FAKE_DIR/booted"); first=$(cut -d' ' -f1 "$FAKE_DIR/order")
queued=false; [ "$first" = "$booted" ] || queued=true
printf '{"status":{"booted":{"image":{"imageDigest":"%s"}},"rollbackQueued":%s}}' "$booted" "$queued"
'''
OTHER = {"findmnt": "echo rw,relatime", "mount": "exit 0", "mountpoint": "exit 0", "sync": "exit 0", "systemd-cat": "cat >/dev/null",
         "timeout": 'while [ $# -gt 0 ]; do case $1 in -k) shift 2 ;; [0-9]*) shift; break ;; *) break ;; esac; done; exec "$@"'}


class Computer:
    def __init__(self, new_starts, guard=True, tries="3", stale_check=True):
        self.stale_check = stale_check
        self._tmp = tempfile.TemporaryDirectory(prefix="nizho-fallback-cuts-")
        self.d = Path(self._tmp.name)
        self.new_starts, self.guard = new_starts, guard
        (self.d / "write.py").write_text(WRITE)
        for name, body in {"grub2-editenv": EDITENV, "bootc": BOOTC, **{k: "#!/bin/sh\n" + v + "\n" for k, v in OTHER.items()}}.items():
            (self.d / name).write_text(body)
            (self.d / name).chmod(0o755)
        (self.d / "greenboot.conf").write_text(f"GREENBOOT_MAX_BOOT_ATTEMPTS={tries}\n")
        # The third start of the new version was cut off: line 1 is the new one, the counter has run out.
        (self.d / "order").write_text(f"{NEW} {OLD}\n")
        (self.d / "grubenv").write_text(f"boot_counter=0\nboot_success=0\n{ID}={NEW}\nfallback=1\n")
        self.e = {"PATH": f"{self.d}:/usr/bin:/bin", "FAKE_DIR": str(self.d), "NIZHO_GRUBENV": str(self.d / "grubenv"),
                  "NIZHO_FALLBACK_MARK": str(self.d / "run-mark"), "NIZHO_GREENBOOT_CONF": str(self.d / "greenboot.conf")}
        self.dead_starts = 0
        self.w = {}
        src = WRITE.replace("d = Path(sys.argv[1])", f"d = Path({str(self.d)!r})")
        exec(src, self.w)

    def close(self):
        self._tmp.cleanup()

    def env(self):
        return self.w["env"]()

    def order(self):
        return (self.d / "order").read_text().split()

    def grub(self):
        """Lines 77 to 92 of grub.cfg (vm-29dec/c2/logs/grub-rule.txt), then the line it starts. GRUB's own writes are not cut."""
        e, default = self.env(), 0
        if e.get("boot_counter", "") != "" and e.get("boot_success") == "0":
            if e["boot_counter"] in ("0", "-1"):
                default = 1
                e["boot_counter"] = "-1"
            else:
                e["boot_counter"] = str(int(e["boot_counter"]) - 1)
        e["boot_success"] = "0"
        self.w["save"](e)
        return self.order()[default]

    def script(self, path, *args):
        subprocess.run(["sh", str(path), *args], env=self.e, capture_output=True, text=True, timeout=20)

    def start(self, cut=None, healthy=True):
        """One start. False: it did not get through (cannot start, or the power went)."""
        booted = self.grub()
        if booted == NEW and not self.new_starts:
            self.dead_starts += 1
            return False
        (self.d / "booted").write_text(booted)
        (self.d / "writes").write_text("0")
        (self.d / "cut").write_text("" if cut is None else str(cut))
        (self.d / "off").unlink(missing_ok=True)
        (self.d / "run-mark").unlink(missing_ok=True)  # /run is new at each start
        if cut == 0:
            (self.d / "off").touch()
        edit, swap = self.w["edit"], self.w["swap"]
        # greenboot-healthcheck.service: our ExecStartPre lines, in the drop-in's order.
        if self.stale_check:
            self.script(STALE)
        if self.guard:
            self.script(GUARD, "hold")
        # greenboot health_check(): which start is this?
        e = self.env()
        recorded = e.get(ID)
        if recorded and recorded != booted:
            # 0.16.6: every id mismatch is taken for GRUB's fallback, whichever line runs (main asks bootc first).
            swap()                      # handle_rollback(Forced): bootc rollback
            edit({}, [ID]); edit({}, ["fallback"])
        elif e.get("fallback") == "1":
            edit({}, ["fallback"])
        if healthy:
            edit({"boot_success": "1"}, []); edit({}, ["boot_counter"])   # set_boot_status(true)
            if self.env().get(ID):
                edit({}, [ID])
        else:
            if self.guard:
                red = self.d / "red.sh"     # run_red(): our script, with the paths of this tree
                red.write_text(RED.read_text().replace("/usr/libexec/nizho-fallback-guard", f"sh '{GUARD}'").replace("/usr/libexec/nizho-upgrade", "true"))
                self.script(red)
            edit({"boot_success": "0"}, [])
        if (self.d / "off").exists():
            return False
        self.writes = int((self.d / "writes").read_text())
        return True

    def run(self, cuts, limit=12):
        """Starts until one gets through, with the power cut as told in the first of them. None: never within the limit."""
        cuts = list(cuts)
        for _ in range(limit):
            if self.start(cuts.pop(0) if cuts and not (self.grub_peek() == NEW and not self.new_starts) else None):
                return (self.d / "booted").read_text()
        return None

    def grub_peek(self):
        e = self.env()
        second = e.get("boot_counter", "") in ("0", "-1") and e.get("boot_success") == "0"
        return self.order()[1 if second else 0]


def points(guard=True, **more):
    """How many writes the start after the fallback makes."""
    c = Computer(True, guard, **more)
    try:
        assert c.start() and (c.d / "booted").read_text() == OLD
        return c.writes
    finally:
        c.close()


class FallbackCuts(unittest.TestCase):
    def after(self, cuts, new_starts, guard=True, **more):
        c = Computer(new_starts, guard, **more)
        self.addCleanup(c.close)
        return c, c.run(cuts)

    def test_left_alone_the_version_before_starts_and_stays(self):
        for guard in (False, True):
            c, got = self.after([], False, guard)
            self.assertEqual((got, c.order(), c.grub_peek(), c.dead_starts), (OLD, [OLD, NEW], OLD, 0))
            self.assertEqual(c.env(), {"boot_success": "1"})

    def test_without_the_guard_a_cut_after_the_swap_takes_the_failed_version_for_ever(self):
        # The fault as seen: this is the order of greenboot alone.
        stuck = [n for n in range(points(False) + 1) if self.after([n], False, guard=False)[1] is None]
        self.assertNotEqual(stuck, [], "the model does not show the fault that the VM showed")

    def test_one_cut_at_any_point_and_a_version_that_cannot_start_is_never_taken_for_ever(self):
        n_points = points()
        self.assertGreaterEqual(n_points, 6)
        for n in range(n_points + 1):
            c, got = self.after([n], False)
            self.assertEqual(got, OLD, f"cut after write {n}")
            self.assertLessEqual(c.dead_starts, 3, f"cut after write {n}")
            self.assertEqual((c.order(), c.grub_peek()), ([OLD, NEW], OLD), f"cut after write {n}")
            self.assertNotIn("boot_counter", c.env(), f"cut after write {n}")

    def test_two_and_three_cuts_in_a_row_at_any_points_still_end_on_the_version_before(self):
        n_points = points()
        for cuts in itertools.chain(itertools.product(range(n_points + 1), repeat=2), ((n, 0, 0) for n in range(n_points + 1))):
            c, got = self.after(cuts, False)
            self.assertEqual((got, c.grub_peek()), (OLD, OLD), f"cuts after writes {cuts}")

    def test_one_cut_at_any_point_with_a_sound_new_version_ends_in_a_settled_state(self):
        # A sound version whose starts were only cut off may be the one that stays; what counts is that the
        # start that got through is line 1 and no counter is left.
        for n in range(points() + 1):
            c, got = self.after([n], True)
            self.assertIsNotNone(got, f"cut after write {n}")
            self.assertEqual((c.order()[0], c.grub_peek()), (got, got), f"cut after write {n}")
            self.assertNotIn("boot_counter", c.env(), f"cut after write {n}")

    def test_what_is_left_four_cuts_in_a_row_the_first_after_the_swap(self):
        # Written down, not solved: the tries for line 1 run out when every one of them is cut off too.
        swap = next(n for n in range(points() + 1) if (lambda c: (c.start(n), c.order())[1])(Computer(False)) == [OLD, NEW])
        c, got = self.after([swap, 0, 0, 0], False)
        self.assertIsNone(got)
        c, got = self.after([swap, 0, 0], False)
        self.assertEqual(got, OLD)

    def test_known_hole_a_failed_check_after_the_swap_leaves_the_old_fault(self):
        # NOT right, only no worse: when a required check fails in the start after the fallback, "back" puts -1
        # back, as greenboot alone leaves it. The swap has worked by then, so the version before is line 1 and
        # GRUB takes line 2 at the next start: the failed version, for ever if it cannot start. Hardly reachable
        # (Nizho's own checks pass in that start), and what would close it is in the guard's header.
        states = []
        for guard in (False, True):
            c = Computer(False, guard)
            self.addCleanup(c.close)
            self.assertTrue(c.start(healthy=False))
            states.append((c.env(), c.order()))
            self.assertEqual((c.order(), c.grub_peek()), ([OLD, NEW], NEW), "the hole: line 2 is the failed version")
            self.assertIsNone(c.run([]), "the hole: never out of it without the start menu")
        self.assertEqual(states[0], states[1], "the same with and without the guard")

    def test_known_hole_a_stale_check_that_does_nothing_is_never_worse_with_the_guard(self):
        # greenboot 0.16.6 then swaps again in the start of the version before (it takes every id mismatch for a
        # fallback). One cut point stays stuck with the guard; without it three do.
        stuck = {}
        for guard in (False, True):
            n_points = points(guard, stale_check=False)
            stuck[guard] = []
            for n in range(n_points + 1):
                c, got = self.after([n], False, guard, stale_check=False)
                # Also stuck: a start got through, but the failed version is the one GRUB takes next.
                if got is None or c.grub_peek() != OLD:
                    stuck[guard].append(n)
        self.assertEqual(len(stuck[False]), 3, stuck)
        self.assertEqual(len(stuck[True]), 1, stuck)

    def test_the_guard_only_acts_when_grub_gave_up(self):
        for counter in (None, "3", "1", "0"):
            c = Computer(False)
            self.addCleanup(c.close)
            (c.d / "grubenv").write_text("boot_success=0\n" + (f"boot_counter={counter}\n" if counter else ""))
            before = c.env()
            c.script(GUARD, "hold")
            self.assertEqual(c.env(), before, counter)
            c.script(GUARD, "back")
            self.assertEqual(c.env(), before, counter)

    def test_it_runs_after_the_note_of_why_and_before_greenboot(self):
        lines = [l for l in DROP_IN.read_text().splitlines() if l.startswith("ExecStartPre=")]
        self.assertEqual(lines[-1], "ExecStartPre=-/usr/bin/timeout -k 5 30 /usr/libexec/nizho-fallback-guard hold", "nizho-upgrade record must still read -1")
        self.assertEqual(len(lines), 3)
        red = RED.read_text().splitlines()
        self.assertLess(red.index("/usr/bin/timeout -k 5 10 /usr/libexec/nizho-fallback-guard back || true"), next(i for i, l in enumerate(red) if "nizho-upgrade" in l and not l.startswith("#")))
        build = (ROOT / "Containerfile").read_text()
        self.assertIn("COPY --chmod=755 system/nizho-fallback-guard /usr/libexec/nizho-fallback-guard\n", build)


if __name__ == "__main__":
    unittest.main()
