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

## The app in front

The app in front gets a larger share of the processor and disk when apps compete (weight 300 against 100 for the others); background apps keep running.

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
