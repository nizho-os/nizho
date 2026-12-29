#!/usr/bin/env python3
"""What nizho-copied hands out, in a hidden KWin of its own (run by hand: needs kwin_wayland, dbus-daemon and wl-copy).

  sh desktop/clipboard/build.sh /tmp/clip/nizho-paste && scripts/test-copied-live.py /tmp/clip/nizho-copied
"""
import importlib.util
import os
import shutil
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
spec = importlib.util.spec_from_file_location("live", os.path.join(HERE, "test-crest-live.py"))
live = importlib.util.module_from_spec(spec)
spec.loader.exec_module(live)


def copy(s, data, *args):
    subprocess.run(["wl-copy", *args], env=s.env, input=data, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=10)


def handed(s, binary, then):
    """What it writes for what is copied now, and how it ends when `then` is copied."""
    p = subprocess.Popen([binary], env=s.env, stdout=subprocess.PIPE)
    s.procs.append(p)
    try:
        p.wait(1)
        waited = False
    except subprocess.TimeoutExpired:
        waited = True
    copy(s, then)
    out = p.communicate(timeout=10)[0]
    return out, waited and p.returncode == 0


def main():
    if len(sys.argv) < 2:
        return live.skip("a built nizho-copied (desktop/clipboard/build.sh)")
    missing = [t for t in ("kwin_wayland", "dbus-daemon", "wl-copy") if not shutil.which(t)]
    if missing:
        return live.skip(", ".join(missing))
    binary = os.path.abspath(sys.argv[1])
    s = live.Session(1)
    try:
        out, ends = handed(s, binary, b"a")
        live.check(out == b"" and ends, "nothing copied yet: nothing, and it waits for the next copy")
        path = os.path.join(s.home, "a.png")
        live.write_png(path, 200, 20, (10, 120, 200))      # small: it has to fit into a pipe that nobody empties
        with open(path, "rb") as f:
            picture = f.read()
        out, ends = handed(s, binary, b"b")
        live.check(out == b"" and ends, "text: nothing")
        copy(s, picture, "--type", "image/png")
        out, ends = handed(s, binary, b"c")
        live.check(out == picture and ends, "a picture: all of it, then it ends with 0 at the next copy")
        copy(s, picture, "--sensitive", "--type", "image/png")
        out, ends = handed(s, binary, b"d")
        live.check(out == b"" and ends, "a picture with a password manager's mark: nothing")
        copy(s, picture, "--type", "image/jpeg")
        out, ends = handed(s, binary, b"e")
        live.check(out == b"" and ends, "another format alone: nothing")
        copy(s, picture, "--primary", "--type", "image/png")
        out, ends = handed(s, binary, b"f")
        live.check(out == b"" and ends, "a picture that is only marked, not copied: nothing")
    finally:
        s.close()
    print("%d failed" % len(live.fails))
    return 1 if live.fails else 0


sys.exit(main())
