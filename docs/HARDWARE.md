# Validated hardware

Nizho itself has not run on real hardware yet. The two laptops below ran ArkaOS builds; Nizho began as a copy of ArkaOS and shares its base, but a result on ArkaOS is not a result on Nizho. No machine is listed here as working. This page records what testers report, including what failed.

## How to run the tool

`nizho-hwreport` prints a Markdown report. It reads files on your computer and runs three read-only tools if they are present: `lspci`, `kscreen-doctor` and `mokutil`. It sends nothing over the network and writes no files. The Containerfile installs it as `/usr/bin/nizho-hwreport`; from a source checkout, run `python3 hardware/nizho-hwreport`.

```
nizho-hwreport --redact-check > report.md
```

The report leaves out serial numbers, MAC and IP addresses, host and user names, Wi-Fi network names, disk labels and UUIDs, and paths in your home folder. The `--redact-check` flag scans the report again and fails if it finds a MAC address, an IP address, or a serial or UUID looking string. Read the report yourself before you post it. The tool's tests (`hardware/test_nizho_hwreport.py`, run in CI) read a made-up file tree, not a real machine.

The checklist at the end of the report is blank. Fill it in by hand with works, partly, broken or not tested. Leave out what you did not try.

## How to submit a report

1. Run the tool as above and fill in the checklist.
2. Open a GitHub issue in this repository and paste the report.
3. Write the image version and how you booted (USB stick, installed, virtual machine).

A report with "broken" lines is as useful as one with "works" lines.

## Tested machines

| Machine | Tested image | Date | What works | What does not | Report link |
| --- | --- | --- | --- | --- | --- |
| Nokia PureBook NKi510UL85S, Intel Core i5-10210U, Intel UHD graphics, 8 GB RAM, AMI Aptio UEFI, BIOS N.1.02 (2020-10-23) | First boot (2026-09-13): a raw image written to a USB stick, image version not recorded. Rollback test (2026-10-12): a USB stick with the image whose base digest is `684ffa4a`. | First boot 2026-09-13. Rollback test 2026-10-12. | Booted from the USB stick; the internal Windows disk was not touched. GRUB, kernel, setup wizard and KDE Plasma desktop at native resolution. Wi-Fi connects, touchpad, brightness and volume keys, suspend and resume. nizho-pulse read a temperature of 51 C. On 2026-10-12 a deliberately broken update rolled back after three failed boots and a healthy update stayed. On 2026-11-21 Arka Install, started with Secure Boot on, installed ArkaOS next to Windows 11 Home (no BitLocker), encrypted with a disk password; Windows still starts. | Browser had no audio (a fix is in the source, not confirmed on this laptop). App Library installs did nothing because no Flathub remote existed (fix in the source, not confirmed). Old image crash-looped the serial login (agetty) on `ttyS0`, and the USB stick had a damaged primary GPT checksum. Everything looked small at first (scaling not recorded). After the 2026-11-21 install, Restart on the installer's last page did nothing once the stick was out, and the firmware kept Windows first in its boot order (both addressed in the source, not tried on the laptop again). | Not recorded |
| HP Victus 15 (15-fa2xxx, board 8DCD, BIOS F.08), Intel Core Raptor Lake-P with Intel graphics and an NVIDIA RTX 3050 6 GB (open nouveau driver), Realtek 8852BTE Wi-Fi, 1 TB disk, Windows on the same disk | An ArkaOS build installed with Arka Install from its live ISO (2026-12-11); image `44.20261211` when the log of 2026-12-13 was taken. | Installed 2026-12-11. Log and battery reading 2026-12-13. | Installed next to Windows in 60 GB of free space, encrypted with a disk password. Windows' EFI partition (100 MB) was full, so the installer made a separate one and left Windows' partitions as they were. ArkaOS and Windows both start from the ArkaOS boot menu. The laptop itself wakes from sleep. | After some wakes from sleep the built-in screen stays black until a restart (Intel driver error "Failed to enable link training"; the fix is in Linux 7.4, which is in a test build and not tried on this laptop yet). One battery reading by hand: about 19 to 22 % an hour in use and about 12 % an hour asleep, cause not known. The Wi-Fi card's firmware crashed once. The clock was 5½ hours ahead at each start until the laptop was online. Brave froze once while closing a window (a fix is in a test build). The start button showed a blank icon (fix in the source, not confirmed). | Not recorded |

Sources: `docs/FIELD-NOTES.md`, `docs/NOKIA-USB-DIAGNOSIS.md`, `docs/RELEASE-VALIDATION.md`, `docs/FEATURES.md`. For the Nokia, these are the project's own notes from one tester; the HP Victus results come from its owner's reports and a system log read on 2026-12-13. They were not made with `nizho-hwreport`, so no hardware report exists for either machine. Bluetooth, webcam, microphone, external monitor, fingerprint and printing are not recorded. The notes of 2026-09-13 also say that fixes made after that test are not confirmed on the laptop.

## Performance

Boot time, idle memory and battery have not been measured on any machine. [PERFORMANCE.md](PERFORMANCE.md)
has the budgets, the measuring script and what to record with each result.

## What we have not tested at all

- Anything on real hardware with a Nizho build. Everything in the table above was on ArkaOS builds.
- Any laptop or desktop other than the two above.
- The Nizho installer on real hardware. Installs next to Windows were done only with ArkaOS's installer, on the two laptops above.
- Dual boot with BitLocker turned on.
- Bluetooth pairing.
- Webcam and microphone.
- Speakers and the headphone jack (browser audio failed once and the fix is unconfirmed).
- External monitors and multiple screens.
- HiDPI scaling on real panels. The first boot looked too small and the scale was not recorded.
  The image now has a login step, `system/nizho-display-scale`, that sets a scale once for each new
  screen from its EDID size when KWin left it at 100%, and on a built-in laptop panel also replaces
  KWin's own first choice. It is tested only with made-up EDIDs and a
  stand-in `kscreen-doctor` (`scripts/test-display-scale.py`). It has not run on a real display or
  a booted Nizho image.
- Touchpad gestures beyond basic pointing.
- Fingerprint readers.
- Printing and scanning.
- AMD graphics, and NVIDIA's own driver. The HP Victus runs its NVIDIA card on the open nouveau driver; nothing on that card was measured.
- Battery life, beyond the one reading by hand on the HP Victus.
- Suspend and resume on any machine other than the two above, and hibernate.
- Secure Boot with a Nizho build on real hardware (an ArkaOS install started with it on, on the Nokia).
- Wi-Fi chips other than the two in the machines above.
- Updates that fail before the system starts, on hardware.
