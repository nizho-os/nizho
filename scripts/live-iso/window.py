#!/usr/bin/env python3
"""Installs through Nizho Install's window as a person does it: with the pointer and the keyboard of the
test machine (QMP), looking at what the window says (its accessibility tree, see window-guest.py).

    window.py install QMP OUT WORK DISK OTHER PIN     from the first page to the last one
    window.py restart QMP OUT WORK                    ticks the recovery key's box and clicks Restart

run.sh starts it (layout `window`). DISK holds Windows and is erased; OTHER is the disk that must stay. On the way
it makes the choices that once ended with another plan than the confirmed one: erase OTHER, back, install next to
Windows, back, erase DISK. The first two plans are held back, so that they answer when the last question is open.
While Nizho is copied the window is killed: the install must go on, and the next window must show it and the key.
Prints PASS lines; on the first thing that is not as expected it stops with a message (exit 1).
In OUT: a picture of every page and its words (window-pages.txt), the plan that was run (plan.json).
In WORK: recovery-key, for run.sh only. The key is black in the pictures and left out of the words.
Commands reach the machine through the shell function S that run.sh exports."""
import json
import os
import re
import select
import subprocess
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
KEY = re.compile(r"\b(?:[cbdefghijklnrtuv]{8}-\s*){7}[cbdefghijklnrtuv]{8}\b")
GUEST = "/run/window-guest.py"
KEY_FIELD = "Read the recovery key aloud"  # what a screen reader finds in the key's place
what, QMP, OUT, WORK = sys.argv[1:5]


def machine(command, **kw):
    return subprocess.Popen(["bash", "-c", 'S "$1"', "S", command], stdin=subprocess.PIPE, stdout=subprocess.PIPE, **kw)


def run(command, text=""):
    p = machine(command, stderr=subprocess.PIPE)
    try:
        out, err = p.communicate(text.encode(), timeout=90)
    except subprocess.TimeoutExpired:
        p.kill()
        stop(f"`{command}` in the live system: no answer within 90 s")
    if p.returncode:
        stop(f"`{command}` in the live system: exit {p.returncode}: {err.decode()[-300:]}")
    return out.decode()


def qmp(*args):
    subprocess.run([sys.executable, "-I", f"{HERE}/qmp.py", QMP, *map(str, args)], check=True, timeout=120)


def as_owner(words):
    """Runs window-guest.py as the account that owns the window, in its session."""
    bus = 'export XDG_RUNTIME_DIR=/run/user/$(id -u); export DBUS_SESSION_BUS_ADDRESS=unix:path=$XDG_RUNTIME_DIR/bus'
    return machine(f"runuser -u nizhosetup -- sh -c '{bus}; exec python3 -I {GUEST} {words}'")


def ok(text):
    print(f"PASS {text}", flush=True)


class Window:
    """What the window shows now. `text` of a widget is its own name, `words` also what is in it."""

    def __init__(self):
        self.reader, self.stopped, self.all = None, False, []
        self.pictures = len([n for n in os.listdir(OUT) if n.startswith("window-") and n.endswith(".png")])

    def read(self):
        for _ in range(2):
            if not self.reader:
                self.reader = as_owner("tree")
            try:
                self.reader.stdin.write(b"\n")
                self.reader.stdin.flush()
                line = self.reader.stdout.readline()
            except BrokenPipeError:
                line = b""
            if line:
                self.all = json.loads(line)
                return self.all
            self.reader = None
        self.all = []  # the window is not there (yet)
        return self.all

    def words(self, w):
        n = self.all.index(w)
        return [x["text"] for x in self.all if x["role"] == "label" and n in x["in"]]

    @property
    def asking(self):
        """The numbers of the open question's widgets; empty when there is none."""
        top = [i for i, w in enumerate(self.all) if w["role"] in ("alert", "dialog")]
        return {i for i, w in enumerate(self.all) if top and (i == top[0] or top[0] in w["in"])}

    @property
    def lines(self):
        """The words of the open question, else of the page."""
        a = self.asking
        inside = a or {i for i, w in enumerate(self.all) for s in w["in"] if self.all[s]["role"] == "scroll"}
        return [w["text"] for i, w in enumerate(self.all) if i in inside and w["role"] == "label" and w["text"]]

    @property
    def page(self):
        return self.lines[0] if self.lines else ""

    def button(self, text):
        """The button that can be used now: with a question open, only the question's own."""
        a = self.asking
        found = [w for i, w in enumerate(self.all) if w["role"] in ("button", "checkbox") and w["text"] == text and (not a or i in a)]
        return found[0] if found else None

    def card(self, title, disk):
        """The way to install `title` on the disk with this path."""
        for w in self.all:
            if w["role"] == "toggle":
                words = self.words(w)
                if words[:1] == [title] and words[1].endswith(f" · {disk}"):
                    return w
        return None

    def wait(self, about, test, seconds=60):
        """Until test() is true and nothing moves any more: the same answer twice."""
        end, last = time.monotonic() + seconds, None
        while time.monotonic() < end:
            now = self.read()
            r = now and test()
            if r and now == last:
                return r
            last = now
            time.sleep(0.1)
        stop(f"waited {seconds} s for: {about}. The window shows: {' | '.join(self.lines)[:900]}")

    def click(self, about, find):
        """Clicks the widget that find() gives, once it can be used; brings it into view with the wheel first."""
        for _ in range(40):
            w = self.wait(about, lambda: (lambda w: w if w and w["on"] else None)(find()))
            x, y, width, height = w["box"]
            x, y = x + width // 2, y + height // 2
            screen = self.all[0]["box"][2:]
            views = [self.all[i]["box"] for i in w["in"] if self.all[i]["role"] == "scroll"]
            if views:
                vx, vy, vw, vh = views[-1]
                if not vy + 4 < y < vy + vh - 4:
                    qmp("wheel", "down" if y > vy else "up", vx + vw // 2, vy + vh // 2, *screen)
                    continue
            qmp("click", x, y, *screen)
            return
        stop(f"could not bring into view: {about}")

    def picture(self, name):
        self.read()
        self.pictures += 1
        name = f"window-{self.pictures:02d}-{name}"
        key = [w["box"] for w in self.all if w["text"] == KEY_FIELD or KEY.search(w["text"])]
        # The field is as wide as its column: its whole box is black, with a margin.
        qmp("shot", f"{OUT}/{name}.png", *([key[0][0] - 8, key[0][1] - 8, key[0][2] + 16, key[0][3] + 16] if key else []))
        with open(f"{OUT}/{name}.png", "rb") as f:
            head = f.read(24)
        size = [int.from_bytes(head[16:20], "big"), int.from_bytes(head[20:24], "big")]
        if size != self.all[0]["box"][2:]:
            stop(f"the window ({self.all[0]['box'][2:]}) does not fill the screen ({size}): the pointer would miss")
        with open(f"{OUT}/window-pages.txt", "a") as f:
            f.write(f"== {name}\n" + "".join(KEY.sub("RECOVERY-KEY", t) + "\n" for t in self.lines) + "\n")


def stop(message):
    try:
        with open(f"{OUT}/window-pages.txt", "a") as f:
            f.write(f"stopped: {KEY.sub('RECOVERY-KEY', message)}\n")
        if win.reader and not win.stopped:
            win.stopped = True
            win.picture("stopped")
    except (OSError, subprocess.SubprocessError, IndexError, SystemExit):
        pass  # the machine may be gone: the message counts
    sys.exit(f"window: {KEY.sub('RECOVERY-KEY', message)}")


win = Window()


def kill_window(calls):
    """Kills the window as a crash does, while the disk is written. The login script starts another one, which must
    show the same install and offer nothing else."""
    held = run("systemd-inhibit --list --no-legend --no-pager")
    if "Install Nizho" not in held:
        stop(f"nothing holds the lid and the power button during the install: {held}")
    old = run("pgrep -x nizho-install-u").split()  # the kernel keeps 15 letters of a name
    if len(old) != 1:
        stop(f"{len(old)} windows, not 1")
    run(f"kill -KILL {old[0]}")
    for _ in range(100):
        new = run("pgrep -x nizho-install-u || true").split()
        if new and new != old:
            break
        time.sleep(0.2)
    else:
        stop("no other window came within 20 s")
    busy = "An install is still running. Leave the computer on."
    win.wait("the running install in the new window", lambda: win.page == "Installing Nizho" and any(t.startswith(busy) for t in win.lines), 60)
    win.picture("installing-other-window")
    if json.loads(run(f"python3 -I {GUEST} apply")) != calls:
        stop("the install did not go on, or another one was started")
    offered = [w["text"] for w in win.all if w["role"] == "button"]
    if [t for t in offered if t in ("Continue", "Back", "Restart", "Restart without installing", "Start over", "Try again")]:
        stop(f"the new window offers more than the running install: {offered}")
    refused = run("/usr/libexec/nizho-install probe || echo exit $?")
    if busy not in refused or "exit 3" not in refused:
        stop(f"the disks can be read for a second install: {refused[-300:]}")


def install(disk, other, pin):
    with open(f"{HERE}/window-guest.py") as f:
        run(f"cat > {GUEST}", f.read())
    usable = lambda text: (lambda b: b and b["on"])(win.button(text))
    go = lambda: win.click("Continue", lambda: win.button("Continue"))

    win.wait("the first page", lambda: win.page == "Before you install", 120)
    win.picture("start")
    go()
    win.wait("the check's result", lambda: win.page == "Check this laptop" and win.button("Check again") and usable("Continue"), 120)
    win.picture("check")
    # The check's answer puts the keyboard on Continue.
    qmp("key", "ret")
    win.wait("the disks", lambda: win.page == "Where to install" and win.card("Next to Windows", disk), 120)
    if win.card("Erase this disk", disk) or win.card("Erase this disk", other):
        stop("a disk to erase is offered without opening the choices for it")
    win.picture("disks")
    held = machine(f"python3 -I {GUEST} hold 1 2")

    def choose(title, path, number=None):
        """Takes the card, goes on to the review, and for a plan that is held back returns its process."""
        if title == "Erase this disk" and not win.card(title, path):
            win.click("the choices that erase a disk", lambda: win.button("Or erase a disk"))
        win.click(f"the card {title} for {path}", lambda: win.card(title, path))
        win.wait(f"only the card {title} for {path} pressed", lambda: [w for w in win.all if w["role"] == "toggle" and w["set"]] == [win.card(title, path)])
        if number is None:
            win.picture("chosen")
        go()
        win.wait("the encryption page", lambda: win.page == "Disk encryption")
        if number == 1:
            # The disk password is asked for first; the PIN is there once the chip opened the installer's test.
            instead = lambda: win.button("Use a PIN instead of a disk password")
            if instead()["set"]:
                stop("the PIN is chosen already")
            win.click("the PIN instead of the disk password", instead)
            win.wait("the page asks for a PIN", lambda: instead()["set"])
            fields = [w for w in win.all if w["role"] == "password"]
            if len(fields) != 2:
                stop(f"{len(fields)} fields for the PIN, not 2")
            for n in (0, 1):
                win.click(f"PIN field {n + 1}", lambda: [w for w in win.all if w["role"] == "password"][n])
                qmp("write", pin)
            win.wait("a PIN that is accepted", lambda: usable("Continue"))
            win.picture("pin")
            qmp("key", "ret")
        else:
            go()
        if number is None:
            return None
        if not select.select([held.stdout], [], [], 60)[0]:
            stop(f"plan {number} did not start within 60 s")
        word, n, pid = held.stdout.readline().decode().split()
        if (word, int(n)) != ("held", number) or run(f"ls /run/nizho-install/plan-*-{number}.json 2>/dev/null || true"):
            stop(f"plan {number} answered before it could be held back")
        win.wait("the review that waits for its plan", lambda: win.page == "Review" and "Checking the plan…" in win.lines)
        win.picture(f"review-waits-{number}")
        for page in ("Disk encryption", "Where to install"):
            win.click("Back", lambda: win.button("Back"))
            win.wait(f"the page {page}", lambda: win.page == page)
        return pid

    late = [choose("Erase this disk", other, 1), choose("Next to Windows", disk, 2)]
    choose("Erase this disk", disk)
    win.wait("the plan", lambda: win.page == "Review" and usable("Erase and install"), 120)
    shown = list(win.lines)
    win.picture("review")
    if not any(t.endswith(f" · {disk}") for t in shown):
        stop(f"the review is not for {disk}: {shown}")
    win.click("Erase and install", lambda: win.button("Erase and install"))
    win.wait("the last question", lambda: win.asking and usable("Erase and install"))
    question = list(win.lines)
    win.picture("question")
    if not question[0].startswith("Erase ") or not question[1].startswith(f"Everything on {disk} is deleted, including the Windows files on it"):
        stop(f"the last question is not about {disk}: {question}")

    # Now the two older plans answer, the newer of them first.
    files = "cd /run/nizho-install; ls plan-*.json"
    before = run(files).split()
    for pid in reversed(late):
        run(f"kill -CONT {pid}; timeout 60 tail --pid={pid} -f /dev/null")
    after = run(files).split()
    if len(before) != 1 or not before[0].endswith("-3.json") or len(after) != 3:
        stop(f"plan files before the late answers: {before}, after them: {after}; expected number 3 alone, then all three")
    time.sleep(2)  # the window has no word for "an old answer was dropped"
    win.wait("the same question after the late plans", lambda: win.lines == question)
    behind = [w["text"] for w in win.all if w["role"] == "label"]
    if [t for t in shown if t not in behind]:
        stop(f"the page behind the question changed: {[t for t in shown if t not in behind]}")
    win.picture("question-after-late-plans")
    ok(f"window: two older plans (erase {other}; next to Windows on {disk}) answered while the last question was open; page and question stayed on erasing {disk}")

    run(f"cp /run/nizho-install/{before[0]} /run/window-shown-plan.json")
    win.click("Erase and install in the question", lambda: win.button("Erase and install"))
    calls = []
    for _ in range(100):
        calls = json.loads(run(f"python3 -I {GUEST} apply"))
        if calls:
            break
        time.sleep(0.2)
    if len(calls) != 1:
        stop(f"{len(calls)} running installs (apply), not 1")
    words = calls[0][2:]
    given = dict(zip(words[::2], words[1::2]))
    plan = json.loads(run("cat /run/window-shown-plan.json"))
    with open(f"{OUT}/plan.json", "w") as f:
        json.dump(plan, f, indent=1)
    size, serial = run(f"lsblk -bdno SIZE,SERIAL {disk}").split()
    want = {"--plan": f"/run/nizho-install/{before[0]}", "--disk": disk, "--size": size, "--serial": serial, "--mode": "erase", "--encrypt": "yes"}
    if given != want:
        stop(f"apply was given {given}, not {want}")
    if run(f"cmp /run/nizho-install/{before[0]} /run/window-shown-plan.json && echo same").strip() != "same":
        stop("the plan file changed after it was confirmed")
    missing = [t for t in plan["review"][1:] if t not in shown]
    if plan["disk"]["path"] != disk or plan["mode"] != "erase" or missing:
        stop(f"the plan that runs is not the one on the page: {plan['disk']['path']}, {plan['mode']}, not shown: {missing}")
    ok(f"window: apply runs the plan that was on the review page: erase {disk}, serial number {serial}, {size} bytes")

    copying = "Copying Nizho onto the disk"

    def step_time(label):
        """The time beside a step: empty until the step has started."""
        i = next((i for i, w in enumerate(win.all) if w["text"] == label), None)
        row = win.all[i]["in"][-1] if i is not None else None
        return next((w["text"] for w in win.all[i + 1:] if w["role"] == "label" and w["in"][-1] == row), "") if row is not None else ""

    end, seen = time.monotonic() + 30 * 60, set()
    while time.monotonic() < end:
        win.read()
        if win.page == "Installing Nizho":
            for name, now in (("installing", True), ("installing-copy", bool(step_time(copying)))):
                if now and name not in seen:
                    seen.add(name)
                    win.picture(name)
                    if name == "installing-copy":
                        kill_window(calls)
        elif win.page in ("Nizho is installed", "The install stopped"):
            break
        time.sleep(1)
    win.wait("the end of the install", lambda: win.page in ("Nizho is installed", "The install stopped"))
    win.picture("end")
    if "installing-copy" not in seen:
        stop("the install ended before its window could be killed")
    if win.page != "Nizho is installed":
        stop(f"the install stopped: {' | '.join(win.lines)[:1500]}")
    if any(KEY.search(w["text"]) for w in win.all):
        stop("the recovery key is in the words a screen reader reads by itself")
    with open(os.open(f"{WORK}/recovery-key", os.O_WRONLY | os.O_CREAT, 0o600), "w") as f:
        f.write(heard_key())
    if usable("Restart"):
        stop("Restart can be clicked before the recovery key's box is ticked")
    ok("window: the last page says that Nizho is installed and shows a recovery key, which is read aloud only when it is asked for; Restart waits for its box")
    left = run("systemd-inhibit --list --no-legend --no-pager | grep 'Install Nizho' || true")
    if json.loads(run(f"python3 -I {GUEST} apply")) or left:
        stop(f"after the end the installer still runs or holds the lid: {left}")
    kept = run("stat -c '%a %U' /run/nizho-install/events").strip()
    if kept != "600 root":
        stop(f"the file with the recovery key is '{kept}', not '600 root'")
    ok("window: killed while Nizho was copied; the install went on to its end and the next window showed it, with the recovery key")


def heard_key():
    """The recovery key as a person gets it who can't see it: Tab to its field, then Enter for the warning and for each group."""
    field = lambda: next((w for w in win.all if w["text"] == KEY_FIELD), None)
    for _ in range(12):
        if (field() or {}).get("focus"):
            break
        qmp("key", "tab")
        win.read()
    else:
        stop("Tab does not reach the recovery key")
    ears = as_owner("listen")

    def hear():
        if not select.select([ears.stdout], [], [], 20)[0]:
            stop("the recovery key's field said nothing within 20 s")
        return ears.stdout.readline().decode().strip()

    if hear() != "ready":
        stop("the window could not be listened to")
    groups = []
    for n in range(9):
        qmp("key", "ret")
        said = json.loads(hear())
        group = re.fullmatch(r"Group (\d) of 8: ((?:[a-z], ){7}[a-z])\.( That was the last group\.)?", said)
        if n == 0 and (group or not said.startswith("People near you will hear the recovery key.")):
            stop("the recovery key is read without a warning")
        if n and not (group and int(group[1]) == n):
            stop(f"press {n + 1} on the recovery key's field did not read group {n}")
        if n:
            groups.append(group[2].replace(", ", ""))
    ears.kill()
    key = "-".join(groups)
    if not KEY.fullmatch(key):
        stop("what was read aloud is not a recovery key")
    return key


def restart():
    box = "I have written down or photographed the Nizho recovery key"
    win.click("the recovery key's box", lambda: win.button(box))
    win.wait("Restart", lambda: win.button(box)["set"] and win.button("Restart")["on"])
    win.picture("key-saved")
    win.click("Restart", lambda: win.button("Restart"))


if what == "install":
    install(*sys.argv[5:8])
else:
    restart()
