# Testing Nizho

The iron rule: **compile success ≠ runtime correctness.** Nothing is "done"
until it has been observed working in a booted VM, and nothing is committed
before that. Security claims additionally require a proof that exercises the
exact deployed artifact (same path, same args, same user).

How a claim is labelled and how a result is recorded is in [EVIDENCE.md](EVIDENCE.md). Results go in
[TEST-LOG.md](TEST-LOG.md).

## The standard verification pass

After every image build:

1. Boot the qcow2 (see BUILDING.md §3).
2. Watch the boot: Plymouth splash (triangles + NIZHO + progress line) should
   appear within ~2 s and hand off to SDDM without a console flash.
3. Login screen: nizho SDDM theme (dark, wordmark, clock). Log in.
4. Desktop: top panel + floating dock + wallpaper; open the launcher.
5. `telnet localhost 4445` (serial) and check the core services:

```sh
systemctl is-active nizhod sddm power-profiles-daemon
bootc status            # composefs active, image digest
systemd-analyze         # boot time
cat /var/log/nizho/privacy.jsonl | tail   # nizhod enforcing
```

6. Privacy proofs (each phase's doc has the full procedure):
   - sandbox: sentinel in real home unreadable via `firefox --shell`
   - DNS: `resolvectl status` shows DoT to 9.9.9.9 (and 2620:fe::fe on a network with IPv6 only)
   - MAC randomization conf present; hostname is `nizho`

## Driving the VM without a keyboard (headless/CI)

QEMU monitor on :4444 accepts `sendkey` and `screendump`:

```sh
printf 'screendump /tmp/shot.ppm\n' | nc -q1 localhost 4444
magick /tmp/shot.ppm shot.png
```

sendkey gotchas: `_` = `shift-minus`, `[` = `bracket_left`, capitals =
`shift-<letter>`. A serial login is more reliable than sendkey for anything
longer than a password. The image has no built-in account: log in with the
account you created in setup.

GUI apps that shell out to hardware tools (bluetoothctl, brightnessctl) hang
forever in a VM with no such hardware — anything of the sort must run under
`timeout` (see `nizho-shell/nizho-sound/src/audio.rs` for the pattern).

## Quality engineering (the current phase)

Feature set is frozen. The work is now reliability, performance, consistency.

### Boot reliability — `scripts/qa-boot-loop.sh`

Boots the image N times headless, records: reached graphical.target (y/n),
time to graphical.target, failed units, nizhod active. Any failure is a bug.
The target set for Developer Preview 1 was 100/100 clean boots. DP1 was released
on 2026-07-11 and that line of its exit checklist
([DP1-EXIT-CRITERIA.md](DP1-EXIT-CRITERIA.md)) was never ticked. No 100-boot run
is recorded for any image.
It logs in over the serial console with the test account you created; set
`QA_USER` and `QA_PASS` before running it, for example
`QA_USER=tester QA_PASS=... scripts/qa-boot-loop.sh`.

### Memory budget

On a settled desktop (2 min after login), per-service RSS via serial:

```sh
for u in nizhod sddm plasmashell kwin_wayland; do
  systemctl show -p MainPID --value $u 2>/dev/null | xargs -I{} \
    awk '/VmRSS/{print "'$u'", $2/1024 " MB"}' /proc/{}/status 2>/dev/null
done
```

Budgets (fail the pass if exceeded): nizhod ≤ 30 MB, each nizho GTK app ≤ 60 MB,
whole desktop idle ≤ 2.5 GB.

### Performance

- `systemd-analyze` + `systemd-analyze blame` every pass; boot target ≤ 20 s
  in the VM, no unit > 5 s.
- App cold-start: launcher, dashboard, App Library, settings each ≤ 1 s to first
  frame (eyeball via screendump timestamps until we instrument).

### Touchpad gestures

`scripts/vm/touchpad-swipe.py` makes swipes as a virtual touchpad; run it as root in the VM. Not run on a Nizho image with
the choices in Settings yet.

- Sign-in screen: `touchpad-swipe.py up --fingers 4`, then `down`, `left` and `right`, and the same with `--fingers 3`. Nothing
  may move, and signing in must work afterwards. `journalctl -b _UID=$(id -u sddm) | grep "choices read"` must find nothing:
  the gestures do not start there.
- Signed in: `journalctl -b _UID=$(id -u NAME) | grep "choices read"` finds a line, and four fingers up opens the overview.
- Lock screen: in Settings give four fingers up "Volume up", lock with Meta + L and make the same eight swipes. The volume and
  the picture stay as they are, also after unlocking.
- The way out in [RECOVERY.md](RECOVERY.md) (Ctrl + Alt + F3): afterwards three fingers up must do nothing and four fingers up
  must still open the overview. With `true` instead of `false` and a restart both work again.
- Moving with the hand, in the VM: `touchpad-swipe.py up --distance 8 --rest 3` and a screendump while it rests: the windows
  are on their way. `up --distance 25 --back 25` ends on the desktop, `up --then down` too, and no window is minimised.
- On a real touchpad, three fingers up, slowly: the windows must start to move before you lift, and go back when you pull back.
  It must feel the same as four fingers up. Three fingers down in the overview, and in the grid that four fingers down opens,
  closes it the same way. Afterwards every window is where it was, and none is minimised.
- On the desktop, three fingers down shows it before you lift, once for each swipe. Again brings the windows back.
- Up and down again quickly, ten times: the overview ends closed and no window is minimised.

### Screen saver

`checks.yml` runs its unit tests, builds its picture and compares the shaders with their checksums. These
six need a graphical KWin and are run by hand. Each starts its own hidden KWin with a private message bus,
home and runtime folder, and draws in software:

```sh
cmake -S desktop/screen-saver -B /tmp/saver && cmake --build /tmp/saver
(cd nizho-shell && cargo build -p nizho-priority -p nizho-screen-saver --bins --examples)
view=/tmp/saver/nizho-screen-saver-view
python3 scripts/test-screen-saver-frames.py --bin $view     # the approved picture, second by second
python3 scripts/test-screen-saver-overlay.py --bin $view    # covers every screen, ends on input
python3 scripts/test-screen-saver-fade.py --bin $view       # appears and leaves without moving
python3 scripts/test-screen-saver-gate.py --view $view      # what keeps it away, what ends it
python3 scripts/test-screen-saver-idle.py --view $view --bin-dir nizho-shell/target/debug
python3 scripts/test-screen-saver-live.py --view $view --saver nizho-shell/target/debug/nizho-screen-saver
```

The last one uses the real lock screen of this computer's KWin; with `--desktop` (see its help) it also puts the
saver over a real panel with Crest. They cannot stand in for the image's own versions, PowerDevil, PipeWire, a
graphics card or a touchpad.
In a VM, `NIZHO_SAVER_IDLE_SECS=20` in the environment of `nizho-priority.service` shortens the wait.

### Consistency audit

Open every shipped surface side by side (screendumps): SDDM → desktop →
launcher → dashboard → App Library → settings → perms → wifi → sound → update →
Dolphin → System Settings. For each: spacing on the 8px grid, radii from the
design-system table, colors are token values (pick pixels and compare), Inter
everywhere, one icon language per row. Any deviation is a bug against
`desktop/nizho-design-system/README.md`.

### User testing

Hand the VM to a non-technical person with one sentence: "use this computer."
Every place they stall is a bug. No explaining, no steering.
