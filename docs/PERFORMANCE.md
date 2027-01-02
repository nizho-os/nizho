# Performance

Nizho has budgets for boot time and memory. The only results so far come from one VM, listed at
the end of this page; nothing has been measured on real hardware. This page says what the budgets
are, how to measure them, and what to write down with each result.

## Budgets

These come from [DP1-EXIT-CRITERIA.md](DP1-EXIT-CRITERIA.md).

| What | Budget | Measured |
|---|---|---|
| Boot time in a VM | 20 s or less | 19.1 s on one boot (VM, 2 GB); three boots still needed |
| nizhod memory | 30 MB or less | 6 MiB PSS or less on one boot (VM, 2 GB): not in the top 25 processes, the 25th of which used 6 MiB |
| Desktop memory at idle | 2.5 GB or less | 1,236 MiB in use on one boot (VM, 2 GB) |

A budget counts as met only when a recorded result below shows it.

## The script

`scripts/measure-baseline.sh` prints one JSON record. It only reads. It changes no setting, starts
or stops nothing and needs no root.

It waits 60 seconds so the desktop can settle, then records:

- `systemd-analyze time` and the 15 slowest units from `systemd-analyze blame`
- memory from `/proc/meminfo` and the 15 processes using the most memory (RSS)
- enabled and running services, for the system and for the user
- the number of processes, the kernel version and the CPU count
- whether it runs in a VM (`systemd-detect-virt`)
- the booted image and digest, when `rpm-ostree status` gives them
- battery readings, when the machine has a battery

A value it cannot read is `null`. Use `--idle SECONDS` to change the wait and `--note TEXT` to add
a note to the record.

RSS counts shared memory once for every process that maps it. Adding up the RSS column gives more
than the machine uses. For the idle desktop budget, use `total` minus `available` from
`memory_kb`.

## In a VM

1. Boot the image as in [TESTING.md](TESTING.md) and sign in to Plasma.
2. Copy the script into the VM and run it as the signed-in user:
   `bash measure-baseline.sh --note "VM, 4 GB, 2 CPUs" > baseline.json`
3. Run it on three separate boots. Boot time in a VM depends on the host, so write down the host
   and the VM's memory and CPU count.

## On a laptop

1. Charge the battery, unplug the charger and close other apps.
2. Sign in and run the script straight away, as above, with a note that names the laptop.
3. For battery use, run it again after a fixed time at idle and compare `energy_now`. Keep the
   screen brightness the same for both runs.

## What to record with every result

- The exact image: the commit it was built from and the image digest. The script records the
  digest when rpm-ostree gives it. Write the commit by hand.
- VM or real hardware. For hardware, the model, CPU, memory and disk.
- The date, and whether it was the first boot after an update. The first boot after an update
  does extra work and is slower.

Results go in a table on this page, one row per run, with a link to the JSON file.

## Settings the image ships for battery and memory

None of these has a measured effect on Nizho yet. Each line says what the setting does, not what
it saves. The checks still needed are in the last list of this section.

- **File-search index on AC power only.** `plocate-updatedb.service` has `ConditionACPower=true`
  (`system/systemd/plocate-updatedb.service.d/10-nizho-ac-power.conf`). On battery the nightly
  run is skipped, so `locate` can be out of date by the days the laptop ran only on battery. A
  machine with no battery is unaffected. The RAID check and the Fedora usage counter timers are
  left as they are.
- **Swap on zram settings.** `/usr/lib/sysctl.d/61-nizho-zram-vm.conf` sets `vm.swappiness=180`,
  `vm.page-cluster=0`, `vm.watermark_boost_factor=0` and `vm.watermark_scale_factor=125`. Fedora
  44 sets none of these, so the kernel defaults applied before. The values are the ones the Arch
  wiki lists for zram swap; they are not tuned to Nizho. The effect is that the kernel swaps
  cold memory to zram earlier and starts background reclaim earlier. zswap is already off in the
  image and is not touched.
- **Gentler update downloads.** `bootc-fetch-apply-updates.service` runs at idle CPU and disk
  priority (`Nice=19`, `CPUSchedulingPolicy=idle`, `IOSchedulingClass=idle`). On battery the run is
  skipped below 40 % charge, and while the last successful download is under 3 days old. When
  NetworkManager reports the connection as metered (`yes` or `yes (guessed)`), it is skipped while
  that download is under 14 days old, and on a new install for 14 days after the setup. The gate is `system/nizho-update-gate`. So a security update can
  wait up to 14 days on a metered link, up to 3 days on a laptop that stays on battery, and longer
  while the charge is always below 40 %. "Download update" in the Updates app gets it at once, at any
  charge. The gate looks once, right before the download, and after a meeting has ended; a download that runs is
  not stopped when the charger is pulled. When the gate cannot tell (no battery, no level, no default
  route, no stamp, `nmcli` failing), it lets the download run. The time of the last success is written to
  `/var/lib/nizho-update/last-success` after each successful run. Nizho still never restarts the
  computer for an update. The skip is a clean skip, not a failed unit. While a meeting is on the run
  waits first, for six hours at most, and this check comes after it.
- **NMI watchdog off.** `/usr/lib/sysctl.d/70-nizho-battery.conf` sets `kernel.nmi_watchdog=0`,
  on battery and on the charger. A processor core stuck with interrupts off is then not reported in
  the log. No saving was measured on Nizho.
- **Power-efficient work queues.** The boot argument `workqueue.power_efficient=1`
  (`/usr/lib/bootc/kargs.d/30-nizho-battery.toml`) lets kernel work marked for it run on any
  processor core. An installed computer gets it with `bootc upgrade`; one that has packages added
  with `nizho-dev system-add` updates with `rpm-ostree`, which does not read `kargs.d`, so it does
  not get the argument. No saving was measured on Nizho.
- **Balanced on battery.** The tuned profile `nizho-balanced-battery` is Fedora's
  `balanced-battery` plus a disk write-back check every 15 s instead of every 5 s (a sudden power
  loss can lose a few more seconds of unsaved data) and, on Intel graphics that offer it, the
  `power_saving` profile. AMD and NVIDIA graphics get nothing extra from Nizho's two lines. A
  computer that UPower does not report as on battery keeps `balanced`. No saving was measured on
  Nizho.
- **Power Saver on battery.** The tuned profile `nizho-powersave` is Fedora's `powersave` plus the
  Intel graphics `power_saving` profile, so the battery saver at 20 %, or choosing Power Saver
  yourself, does not put the graphics back to `base`. On the charger Power Saver is Fedora's
  `powersave`. No saving was measured on Nizho.
- **A second NVIDIA card without a driver may sleep.** When the open driver cannot start the card, or the computer was
  started with basic graphics, the kernel keeps the card awake. The udev rule `81-nizho-unused-nvidia.rules` then sets
  its `power/control` to `auto`. It leaves alone a card that has a driver, the card that shows the picture, a card in a
  box outside the computer, and cards behind one Intel port (8086:1901) after which some cards do not come back. AMD
  cards are not covered. Whether the power is really cut depends on the laptop. Tested with made-up devices only; no
  saving was measured.
- **Power parts checked at build.** The image says so ([LEFT-OUT-PARTS.md](LEFT-OUT-PARTS.md)) if `tuned-ppd`,
  `intel-lpmd`, `thermald`, the Intel video driver or systemd's autosuspend device list is missing. The build checks
  that they are installed, not that they run, and no saving was measured on Nizho.

Checks still needed in a VM or on a laptop:

- `systemctl cat plocate-updatedb.service` shows the drop-in; with the VM's battery faked as
  discharging (`upower` or a QEMU battery), `systemctl start plocate-updatedb.service` ends as
  skipped.
- `sysctl vm.swappiness vm.page-cluster vm.watermark_boost_factor vm.watermark_scale_factor`
  prints the four values after boot.
- With the VM on battery at 40 % or more and a stamp under 3 days old, `systemctl start
  bootc-fetch-apply-updates.service` is skipped (`journalctl -u` shows the gate's line); with the
  stamp removed or older than 3 days it runs, below 40 % it does not, and a successful run rewrites the stamp.
- `systemctl show bootc-fetch-apply-updates.service -p Nice -p CPUSchedulingPolicy -p
  IOSchedulingClass` shows the idle values.
- Real `nmcli -t -g GENERAL.METERED dev show <default device>` output on a Wi-Fi connection set to
  metered, to confirm the gate reads it as metered.
- In a VM after boot: `sysctl kernel.nmi_watchdog` prints 0 (a VM without performance counters
  prints 0 anyway), `cat /sys/module/workqueue/parameters/power_efficient` prints `Y`, and
  `/proc/cmdline` still has the arguments the image had before.
- On a VM installed from an older image, after `bootc upgrade` and a restart: the same, and any
  argument added at install time is still there.
- In a VM: `tuned-adm profile nizho-balanced-battery`, then `tuned-adm verify` and `sysctl
  vm.dirty_writeback_centisecs` (1500); `tuned-adm profile balanced` puts it back to 500.
  `journalctl -u tuned` shows no error for the `sysfs` lines.
- On a laptop, unplugged: `tuned-adm active` shows `nizho-balanced-battery` while KDE shows
  Balanced and `nizho-powersave` while it shows Power Saver; plugged in they show `balanced` and
  `powersave`; Performance shows `throughput-performance` as before. After `systemctl restart tuned tuned-ppd`, the same.
- On an Intel laptop, unplugged: `cat /sys/class/drm/card*/gt/gt*/slpc_power_profile` (i915) or
  `.../device/tile*/gt*/freq0/power_profile` (xe) shows `[power_saving]`; plugged in, `[base]`.
- On the laptops, idle power from `energy_now` with and without the three settings, before any
  claim about battery life.
## The app in front

The app in front gets a larger share of the processor and disk when apps compete (weight 300 against 100 for the others); background apps keep running.

Battery saver (on battery at 20 % or less, or switched on in Settings › Battery) limits each background app to half of one processor. Switched off by hand at 20 % or less, it stays off until the charger was connected. Not limited: the app in front, terminals, and an app that is in a video call or uses the microphone, the camera or the screen, as the privacy indicator reports it. When the indicator cannot say which app that is (most sound goes through a layer that gives only a name the app chose), no app is limited while it lasts. During a call this holds until the call ends, two minutes after camera, screen and microphone are free. Tested with unit tests only (the rules, the reading of the indicator's list, which programs run in an app's group); not yet tested in a VM or with a real call.

The switch in Settings is On only while the saver runs. If the power saver profile cannot be turned on, the switch goes back to Off and the row says so; on low battery the apps are limited without it. Choosing another power profile turns the saver off. When it turns off, the power profile from before comes back. `journalctl --user -u nizho-priority` has a line for each time it turned on or off and for each refusal. Until 30 December 2026 the switch did nothing: Settings sent its value in a form the service refuses. `scripts/test-battery-saver-live.py` clicks the real switch, with Fedora's own `tuned-ppd` and stand-ins for tuned, UPower and the files under `/sys`; not yet seen on a laptop, and no saving was measured.

## Results

### 7 December 2026: 2 GB clean-up, in a VM

**VM only, not real hardware.** One run of each measurement, so treat small differences as noise.

- **Image:** branch `test/low-memory`, commit 1f33bc9, image version 44.20261205.0, digest
  `sha256:a82f0856…`, installed from the CI stick image to a fresh virtual disk.
- **VM:** QEMU/KVM, q35, 2 vCPUs, virtio disk and display, 2 GB of memory unless a row says
  otherwise.
- **Method:** the read-only commands of the earlier baseline (`free -m`, `zramctl`,
  `/proc/pressure/memory`, PSS from `/proc/*/smaps_rollup`, `systemd-analyze`), not
  `scripts/measure-baseline.sh`. The comparison is with a 5 December measurement of the image
  without these changes, in the same VM settings with the same commands.

**What the image changes:** zram is 1.5 times memory up to 6 GB, or Fedora's default (the
memory size, up to 8 GB) when that is larger, and it is compressed with zstd; the calendar reminder, and with it Akonadi and MySQL, starts
only for people who use KMail, KOrganizer or Kontact; the on-screen keyboard runs only with a
touchscreen or when turned on; ModemManager starts only when a modem is plugged in; abrt is
removed; rsyslog and atd no longer start at boot.

**Idle, 2 minutes after sign-in:**

| | Before (5 Dec) | After (7 Dec) |
|---|---|---|
| Memory in use / available (MiB of 1,944) | 1,230 / 714 | 1,236 / 708 |
| zram in use | 439 MiB | 3 MiB |
| Akonadi and MySQL processes | running (about 260 MiB) | none |
| plasma-keyboard | running | not running |
| Boot to `graphical.target` | | 19.1 s (kernel 1.1, initrd 1.9, userspace 16.1) |

Memory in use is about the same, but before, the kernel had already compressed about 440 MiB
into zram to stay within 2 GB. After, the idle desktop fits in memory with almost nothing in
zram.

**Opening apps one after another** (Dolphin, Konsole, then Firefox with Wikipedia, YouTube's
home page, a GitHub repository and a second Wikipedia page):

| Step | Before: available / zram in use (MiB) | After: available / zram in use (MiB) |
|---|---|---|
| + Dolphin | 669 / 436 | 875 / 105 |
| + Konsole | 638 / 432 | 847 / 105 |
| + Firefox, 1 page | 468 / 1,113 | 511 / 513 |
| + 2nd tab | 511 / 1,414 | 497 / 765 |
| + 3rd tab | 447 / 1,395 | 486 / 811 |
| + 4th tab | not run | 349 / 946 |

zram size was 1.9 GB before and 2.8 GB after. Nothing was killed in either run. Memory pressure
(`some avg60`) peaked at 3.8 % before and 4.9 % after.

**nizhod start-up:** the first full check took 8.3 s and 12.8 s on two boots. Almost all of it
is the firewall control (7.9 s and 12.5 s, spent in `firewall-cmd` queries); the other five
controls took under 0.3 s together.

**Checked in the same VM:**

- After sign-in, none of these run: Akonadi, MySQL, kalendarac, plasma-keyboard, abrt,
  ModemManager, rsyslog, atd.
- Opening KOrganizer starts the calendar reminder; after signing in again it starts at login.
- Turning the on-screen keyboard on is kept after signing in again. With a virtual touchscreen
  (`virtio-multitouch-pci`) it runs without being turned on.
- Plugging in a USB serial adapter starts ModemManager. NetworkManager logged no modem warnings.
- A crashed app still produces a core dump and DrKonqi starts for it.
- The journal keeps earlier boots (`journalctl --list-boots`).
- zram at 4 GB is 5.7 G and at 8 GB 7.7 G, zstd in both.
- CUPS still starts at boot (through `cups.path`) and stayed running; `lpstat -r` reports the
  scheduler running. Printing to a real printer was not tried.

**Not checked:** a calendar reminder actually firing, printing, real hardware, and any machine
with 2 GB of physical memory.
