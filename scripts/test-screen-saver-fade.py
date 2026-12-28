#!/usr/bin/env python3
"""Look at the screen saver appearing and leaving: in every frame the picture must reach all four
edges of both screens (no compositor animation that shrinks or slides it), leave by fading, and
go at once when it is told to (the lock).

Runs on the hidden nested KWin of test-screen-saver-overlay.py, with a magenta window on each
screen, once with KWin's default effects and once with its other window effects switched on too.
The fades are stretched (NIZHO_SAVER_FADE_SCALE) so that enough frames can be captured.

Run: python3 scripts/test-screen-saver-fade.py --bin PROGRAM [--keep FOLDER]
"""

import argparse
import importlib.util
from pathlib import Path
import re
import signal
import sys
import tempfile
import time

sys.dont_write_bytecode = True
ROOT = Path(__file__).resolve().parent.parent
_spec = importlib.util.spec_from_file_location("overlay", ROOT / "scripts" / "test-screen-saver-overlay.py")
overlay = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(overlay)

SLOW = "6"
EFFECTS = "[Plugins]\nfadeEnabled=true\nglideEnabled=true\nfadedesktopEnabled=true\n"


def points(width, height):
    """Eight places at the edge (inside what a fractional scale crops) and one well inside."""
    xs, ys = (3, width // 2, width - 4), (3, height // 2, height - 4)
    return [(x, y) for x in xs for y in ys if (x, y) != (width // 2, height // 2)], (width // 5, height // 2)


def amount(pixel):
    """How far a pixel has gone from the magenta underneath; the saver's picture is never magenta."""
    r, g, b = pixel
    return max(255 - r, g, 255 - b)


def frames_during(h, process, seconds):
    """(screen, edge amounts, inside amount) for frames captured while the program runs."""
    seen, end = [], time.monotonic() + seconds
    while time.monotonic() < end and process.poll() is None:
        for screen, (width, height, _) in overlay.SCREENS.items():
            shot = h.capture(screen)
            edges, inside = points(width, height)
            seen.append((screen, [amount(shot.getpixel(p)) for p in edges], amount(shot.getpixel(inside))))
    return seen


def judge(check, name, seen):
    # Where the picture is there at all, it is there at every edge: a smaller rectangle leaves the
    # edges magenta while the inside has changed.
    short = [(s, min(e), i) for s, e, i in seen if i >= 12 and min(e) < 3]
    partial = sum(1 for _, _, i in seen if 12 <= i < 150)
    screens = {s for s, _, i in seen if i >= 12}
    check(f"{name}: all four edges in every frame", not short and screens == set(overlay.SCREENS),
          f"{len(seen)} frames, {len(short)} short of an edge {short[:2]}")
    check(f"{name}: it fades", partial >= 2, f"{partial} part-way frames, inside {[i for _, _, i in seen][:12]}")


def clear(h):
    return all(all(amount(h.capture(s).getpixel(p)) < 3 for p in points(w, ht)[0])
               for s, (w, ht, _) in overlay.SCREENS.items())


def run(h, check, label):
    (h.work / "victim.qml").write_text(overlay.VICTIM)
    for number, screen in enumerate(overlay.SCREENS):
        process = h.start(["qml6", str(h.work / "victim.qml")], f"victim-{number}.log")
        time.sleep(2)
        h.place(process.pid, screen)
    h.input.warp(400, 400)
    time.sleep(1)

    def appear():
        return h.saver(wait=0, NIZHO_SAVER_FADE_SCALE=SLOW)

    saver = appear()
    judge(check, f"{label}, appearing", frames_during(h, saver, 6.5))
    time.sleep(1)
    h.input.key(overlay.KEY_A, 1)
    h.input.key(overlay.KEY_A, 0)
    seen = frames_during(h, saver, 5)
    code, _ = overlay.ended(saver)
    judge(check, f"{label}, leaving on a key", seen)
    check(f"{label}, gone afterwards", code == 0 and clear(h), f"exit {code}")

    saver = appear()
    time.sleep(7)
    saver.send_signal(signal.SIGUSR1)
    seen = frames_during(h, saver, 5)
    judge(check, f"{label}, leaving when asked (SIGUSR1)", seen)
    overlay.ended(saver)

    # KWin picks its animations by the surface's name; a "dock" gets none. (While our own fade has
    # hardly begun a compositor animation cannot be seen, so this is asked for directly.)
    saver = h.saver(WAYLAND_DEBUG="1", log="names.log")
    saver.send_signal(signal.SIGTERM)
    overlay.ended(saver)
    names = re.findall(r"get_layer_surface\(.*\"(.*?)\"\)", (h.work / "names.log").read_text())
    check(f"{label}, every surface is a dock to KWin", len(names) == 3 and set(names) == {"dock"}, f"{names}")

    saver = appear()
    time.sleep(7)
    saver.send_signal(signal.SIGTERM)    # what the lock sends
    _, took = overlay.ended(saver)
    check(f"{label}, SIGTERM ends it at once, no fade", took < 0.3 and clear(h), f"{took:.2f} s")

    # The real length of the way out, by the program's own messages to KWin: from sending the key until
    # the picture has been taken off the last screen. The keyboard is held for half a second longer.
    saver = h.saver(wait=2.5, WAYLAND_DEBUG="1", log="out.log")
    pressed, started = time.time() % 60, time.monotonic()
    h.input.key(overlay.KEY_A, 1)
    h.input.key(overlay.KEY_A, 0)
    code, _ = overlay.ended(saver)
    exited = time.monotonic() - started
    gone = re.findall(r"^\[\d+:\d+:([\d.]+)\].*-> zwlr_layer_surface_v1[#@]\d+\.destroy", (h.work / "out.log").read_text(), re.M)
    took = (float(gone[len(overlay.SCREENS) - 1]) - pressed) % 60
    check(f"{label}, on a key the picture is gone within 0.4 s", len(gone) == 3 and took < 0.4, f"{took:.2f} s")
    check(f"{label}, and the program within a second", code == 0 and 0.5 <= exited < 1, f"{exited:.2f} s")

    # One frame for each change of the picture: the clock ticks 30 times a second. Asked on one small
    # screen, where even software drawing could keep up with 60.
    h.doctor("output.Virtual-1.disable", "output.Virtual-0.addCustomMode.640.400.60000.full")
    mode = re.search(r"(\d+):640x400", h.doctor("-o")).group(1)
    h.doctor(f"output.Virtual-0.mode.{mode}", "output.Virtual-0.scale.1")
    saver = h.saver(wait=0, WAYLAND_DEBUG="1", log="frames.log")
    time.sleep(8)
    saver.send_signal(signal.SIGTERM)
    overlay.ended(saver)
    text = (h.work / "frames.log").read_text()
    screen = re.findall(r"get_layer_surface\(new id \S+, (wl_surface[#@]\d+), wl_output", text)[0]
    stamps = [int(a) * 3600 + int(b) * 60 + float(c) for a, b, c in
              re.findall(r"^\[(\d+):(\d+):([\d.]+)\].*-> " + re.escape(screen) + r"\.commit\(\)", text, re.M)]
    rate = sum(1 for t in stamps if stamps[0] + 2 <= t < stamps[0] + 6) / 4
    check(f"{label}, about 30 frames a second, not 60", 22 <= rate <= 36, f"{rate:.1f} frames a second")


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--bin", required=True, help="the built view")
    args = parser.parse_args()
    check = overlay.Checks()
    for label, config in (("default effects", ""), ("more effects on", EFFECTS)):
        with tempfile.TemporaryDirectory(prefix="saver-") as temp:
            work = Path(temp)
            environment = overlay.frames.environment

            def with_config(folder):
                env = environment(folder)
                (folder / "config" / "kwinrc").write_text(config)
                return env

            overlay.frames.environment = with_config
            hidden = overlay.Hidden(work, str(Path(args.bin).resolve()))
            try:
                run(hidden, check, label)
            finally:
                hidden.stop()
                overlay.frames.environment = environment
    print("PASS" if not check.failed else f"FAIL: {check.failed}")
    return 1 if check.failed else 0


if __name__ == "__main__":
    sys.exit(main())
