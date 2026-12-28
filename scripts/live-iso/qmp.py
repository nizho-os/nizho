#!/usr/bin/env python3
"""qmp.py SOCKET shot FILE.png [X Y W H] | type TEXT | write TEXT | key NAME... | click X Y OF-W OF-H |
wheel down|up X Y OF-W OF-H | unplug ID | plug ID FILE DEVICE,PROPERTIES | quit — drive the test VM over QMP.
`shot` with a box leaves that part of the picture black (a recovery key).
`key` presses each named key once (qcodes: down, up, ret, esc), one second apart.
`type` sends TEXT and Enter one key at a time (for the disk passphrase prompt); `write` leaves out Enter.
`click` and `wheel` put the pointer at X, Y of a screen OF-W by OF-H (needs an absolute pointer, usb-tablet).
`unplug` takes the disk with the device id ID out and waits until the system has let go of it; `plug` puts the
raw disk FILE in as ID, on DEVICE with its PROPERTIES (serial number, slot)."""
import json, os, socket, struct, sys, time, zlib

s = socket.socket(socket.AF_UNIX)
s.connect(sys.argv[1])
f = s.makefile("rw")
f.readline()


def cmd(c, **a):
    f.write(json.dumps({"execute": c, "arguments": a} if a else {"execute": c}) + "\n")
    f.flush()
    while True:
        r = json.loads(f.readline())
        if "return" in r or "error" in r:
            return r


def event(name, device):
    s.settimeout(90)
    while True:
        r = json.loads(f.readline())
        if r.get("event") == name and r.get("data", {}).get("device") == device:
            return


def png(ppm, out, black=None):
    with open(ppm, "rb") as g:
        data = g.read()
    parts = data.split(b"\n", 3)
    w, h = map(int, parts[1].split())
    px = parts[3]
    if black:
        x, y, bw, bh = black
        x, right = max(x, 0), min(x + bw, w)
        px = bytearray(px)
        for row in range(max(y, 0), min(y + bh, h)):
            px[(row * w + x) * 3:(row * w + right) * 3] = bytes((right - x) * 3)
    raw = b"".join(b"\0" + px[y * w * 3:(y + 1) * w * 3] for y in range(h))
    chunk = lambda t, d: struct.pack(">I", len(d)) + t + d + struct.pack(">I", zlib.crc32(t + d))
    with open(out, "wb") as g:
        g.write(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0))
                + chunk(b"IDAT", zlib.compress(raw, 6)) + chunk(b"IEND", b""))


cmd("qmp_capabilities")
op = sys.argv[2]
if op == "shot":
    ppm = sys.argv[3] + ".ppm"
    cmd("screendump", filename=os.path.abspath(ppm))
    time.sleep(1)
    png(ppm, sys.argv[3], [int(n) for n in sys.argv[4:8]])
    os.remove(ppm)
elif op in ("type", "write"):
    shifted = {"!": "1", "@": "2", "#": "3", "$": "4", "%": "5", "^": "6", "&": "7", "*": "8", "(": "9", ")": "0", "_": "minus", "+": "equal"}
    names = {" ": "spc", "-": "minus", "=": "equal", ".": "dot", ",": "comma", "/": "slash"}
    for ch in sys.argv[3] + ("\n" if op == "type" else ""):
        if ch == "\n":
            keys = ["ret"]
        elif ch in shifted:
            keys = ["shift", shifted[ch]]
        elif ch.isupper():
            keys = ["shift", ch.lower()]
        else:
            keys = [names.get(ch, ch)]
        cmd("send-key", keys=[{"type": "qcode", "data": k} for k in keys], **{"hold-time": 40})
        time.sleep(0.12)
elif op == "key":
    for k in sys.argv[3:]:
        cmd("send-key", keys=[{"type": "qcode", "data": k}], **{"hold-time": 80})
        time.sleep(1)
elif op in ("click", "wheel"):
    button = "left" if op == "click" else "wheel-" + sys.argv.pop(3)
    x, y, w, h = (int(n) for n in sys.argv[3:7])
    at = [{"type": "abs", "data": {"axis": a, "value": n * 32767 // of}} for a, n, of in (("x", x, w), ("y", y, h))]
    press = lambda down: [{"type": "btn", "data": {"button": button, "down": down}}]
    for events in (at, press(True), press(False)):
        cmd("input-send-event", events=events)
        time.sleep(0.08)
elif op == "unplug":
    r = cmd("device_del", id=sys.argv[3])
    if "error" in r:
        sys.exit(f"device_del: {r['error']['desc']}")
    event("DEVICE_DELETED", sys.argv[3])
    cmd("blockdev-del", **{"node-name": sys.argv[3] + "-file"})  # only a disk that `plug` put in has it
elif op == "plug":
    name, driver, *more = sys.argv[3], *sys.argv[5].split(",")
    r = cmd("blockdev-add", **{"driver": "raw", "node-name": name + "-file", "file": {"driver": "file", "filename": os.path.abspath(sys.argv[4])}})
    if "error" not in r:
        r = cmd("device_add", driver=driver, id=name, drive=name + "-file", **dict(p.split("=") for p in more))
    if "error" in r:
        sys.exit(f"could not put the disk in: {r['error']['desc']}")
elif op == "quit":
    cmd("quit")
