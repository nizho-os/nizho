#!/usr/bin/env python3
"""Check that nizho-screen-saver-view draws the approved picture.

Takes stills with `--shot` on a hidden nested KWin with software GL and compares them with
desktop/screen-saver/reference.py drawn without dither. Its own runtime folder, home and message
bus; nothing of the running session is used. Needs kwin_wayland, dbus-run-session, numpy, Pillow,
rsvg-convert, and cmake with Qt 6 when no program is given.

Run: python3 scripts/test-screen-saver-frames.py [--bin PROGRAM] [--size WxH[@SCALE]] [--keep FOLDER]
"""

import argparse
import multiprocessing
import os
from pathlib import Path
import shutil
import signal
import subprocess
import sys
import tempfile
import time

sys.dont_write_bytecode = True
ROOT = Path(__file__).resolve().parent.parent
SOURCE = ROOT / "desktop" / "screen-saver"
sys.path.insert(0, str(SOURCE))

import numpy as np
from PIL import Image
import reference

SECONDS = [0, 4, 9.5, 11, 12.5, 15, 17.5, 20, 22.5, 24, 25.5, 27]
MEAN_LIMIT, TAIL_LIMIT = 1.0, 4.0
AT_ONCE = 4

BUS = """<busconfig>
  <type>session</type>
  <listen>unix:tmpdir=/tmp</listen>
  <policy context="default">
    <allow send_destination="*"/>
    <allow eavesdrop="true"/>
    <allow own="*"/>
  </policy>
</busconfig>
"""


def environment(work):
    env = {"PATH": "/usr/bin:/bin", "LANG": "C.UTF-8", "LIBGL_ALWAYS_SOFTWARE": "1", "GALLIUM_DRIVER": "llvmpipe",
           "NIZHO_SAVER_ALLOW_SOFTWARE": "1"}
    mesa = "/usr/share/glvnd/egl_vendor.d/50_mesa.json"
    if os.path.exists(mesa):     # beside the NVIDIA driver, LIBGL_ALWAYS_SOFTWARE alone leaves EGL on the card
        env["__EGL_VENDOR_LIBRARY_FILENAMES"] = mesa
    for name, folder in (("HOME", "home"), ("XDG_CONFIG_HOME", "config"), ("XDG_CACHE_HOME", "cache"),
                         ("XDG_DATA_HOME", "data"), ("XDG_RUNTIME_DIR", "run")):
        (work / folder).mkdir(mode=0o700, exist_ok=True)
        env[name] = str(work / folder)
    return env


def shoot(program, work, width, height, scale):
    """Stills of every second in SECONDS from a hidden screen of this size; returns their paths."""
    env = environment(work)
    (work / "bus.conf").write_text(BUS)
    with open(work / "kwin.log", "w") as log:
        kwin = subprocess.Popen(
            ["dbus-run-session", f"--config-file={work / 'bus.conf'}", "--", "kwin_wayland", "--virtual",
             # KWin multiplies these by the scale, so they are the logical size.
             "--width", str(round(width / scale)), "--height", str(round(height / scale)), "--scale", str(scale),
             "--socket", "saver-test",
             "--no-lockscreen", "--no-global-shortcuts"],
            env=env, stdout=log, stderr=log, start_new_session=True)
    try:
        socket = work / "run" / "saver-test"
        for _ in range(200):
            if socket.exists():
                break
            if kwin.poll() is not None:
                sys.exit("kwin_wayland stopped:\n" + (work / "kwin.log").read_text())
            time.sleep(.1)
        else:
            sys.exit("kwin_wayland gave no socket:\n" + (work / "kwin.log").read_text())
        client = dict(env, WAYLAND_DISPLAY="saver-test", QT_QPA_PLATFORM="wayland",
                      DBUS_SESSION_BUS_ADDRESS=f"unix:path={work / 'no-bus'}")
        shots = [work / f"shot-{s:04.1f}.png" for s in SECONDS]
        for i in range(0, len(SECONDS), AT_ONCE):
            group = []
            for sec, path in zip(SECONDS[i:i + AT_ONCE], shots[i:i + AT_ONCE]):
                group.append(subprocess.Popen([program, "--shot", str(sec), str(path)], env=client,
                                              stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True))
            try:
                for sec, process in zip(SECONDS[i:i + AT_ONCE], group):
                    output = process.communicate(timeout=60)[0]
                    if process.returncode:
                        sys.exit(f"--shot {sec} failed ({process.returncode}):\n{output}")
            finally:
                for process in group:
                    if process.poll() is None:
                        process.kill()
        return shots
    finally:
        stop(kwin)


def stop(leader):
    """Ends our own process group (the bus and KWin) and waits until all of it has gone."""
    for sig in (signal.SIGTERM, signal.SIGKILL):
        try:
            os.killpg(leader.pid, sig)
            for _ in range(100):
                time.sleep(.1)
                leader.poll()
                os.killpg(leader.pid, 0)
        except ProcessLookupError:
            return


def draw(job):
    sec, width, height = job
    return reference.frame(sec, width, height, dither=False)


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--bin", help="the built program; built into a temporary folder when not given")
    parser.add_argument("--size", default="1920x1200", help="screen size in real pixels, optionally @scale")
    parser.add_argument("--keep", help="folder to copy the stills into")
    args = parser.parse_args()
    size, _, scale = args.size.partition("@")
    width, height = (int(v) for v in size.split("x"))
    scale = float(scale or 1)

    with tempfile.TemporaryDirectory(prefix="saver-") as temp:
        work = Path(temp)
        program = args.bin
        if not program:
            build = work / "build"
            for command in (["cmake", "-S", str(SOURCE), "-B", str(build), "-DCMAKE_BUILD_TYPE=Release"],
                            ["cmake", "--build", str(build), "-j3"]):
                subprocess.run(command, check=True, stdout=subprocess.DEVNULL)
            program = str(build / "nizho-screen-saver-view")
        shots = shoot(str(Path(program).resolve()), work, width, height, scale)
        if args.keep:
            Path(args.keep).mkdir(parents=True, exist_ok=True)
            for path in shots:
                shutil.copy(path, args.keep)
        with multiprocessing.get_context("fork").Pool(AT_ONCE) as pool:
            references = pool.map(draw, [(s, width, height) for s in SECONDS])

        failed = 0
        print(f"{width}x{height} at scale {scale:g}: mean difference <= {MEAN_LIMIT}, 99.9th percentile <= {TAIL_LIMIT}")
        for sec, path, want in zip(SECONDS, shots, references):
            got = np.asarray(Image.open(path).convert("RGB"))
            if got.shape != want.shape:
                print(f"  {sec:>5}  FAIL  size {got.shape[1]}x{got.shape[0]}")
                failed += 1
                continue
            diff = np.abs(got.astype(np.int16) - want.astype(np.int16))
            mean, tail = diff.mean(), np.percentile(diff.max(axis=2), 99.9)     # worst channel of each pixel
            good = mean <= MEAN_LIMIT and tail <= TAIL_LIMIT
            failed += not good
            print(f"  {sec:>5}  {'ok  ' if good else 'FAIL'}  mean {mean:.3f}  99.9th {tail:.1f}  max {diff.max()}")
        print("PASS" if not failed else f"FAIL: {failed} of {len(SECONDS)}")
        return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
