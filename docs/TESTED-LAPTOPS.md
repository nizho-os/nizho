# Tested laptops: installing next to Windows

**One Nizho install is recorded on real hardware:** the Nokia in the top row, on 2026-12-23. The two
other rows are **ArkaOS** installs, the project Nizho comes from. They say something about the
installer's approach and about these machines, but they are not Nizho tests. One install does not
mean Nizho works on other laptops.

This page is about installing to the internal disk. On 2026-12-25 a Nizho test build also ran on the HP Victus from a
USB stick; its disk was not used for that. Booting from a USB stick and what worked afterwards is in [HARDWARE.md](HARDWARE.md).

## Recorded installs

| Laptop | Image | Date | Secure Boot | What was done |
| --- | --- | --- | --- | --- |
| Nokia PureBook X14, Intel Core i5-10210U, 8 GB RAM | **Nizho**, a test build, newer than the public image (commit `9e8abd5`) | 2026-12-23 | On | From the USB installer, next to Windows, disk encrypted. Both systems start. The disk PIN and the recovery key both opened the disk. The start order had to be set by hand in the firmware settings, because the laptop kept starting an old ArkaOS boot loader. The first start of Windows from the Nizho menu showed Windows' recovery screen. After Continue, Windows started. The cause is not known. |
| The same Nokia, before | ArkaOS, not Nizho | 2026-11-21 | On | Dual boot with Windows |
| HP Victus, Intel Raptor Lake, NVIDIA RTX 3050 | ArkaOS, not Nizho | 2026-12-11 | Not recorded | Dual boot with Windows |

All three are the project's own notes of one install each. No hardware report (`nizho-hwreport`) is
published for them. What was not tried on the Nokia with Nizho is in [HARDWARE.md](HARDWARE.md).

## Add a laptop

Copy this block, fill in what you saw, and write "not tested" or "not recorded" for the rest.
A report of a failed install is as useful as a successful one.

```
Laptop (maker, model, processor, graphics):
Image (Nizho or ArkaOS, version):
Date:
Secure Boot (on / off / not recorded):
BitLocker in Windows (on / off / not recorded):
Storage mode in firmware (AHCI / RAID, RST or VMD / not recorded):
Install (next to Windows / empty disk / erase):
"Check this laptop" lines marked needs action or could not check:
Nizho starts (yes / no / not tested):
Windows starts afterwards (yes / no / not tested), and how (Nizho menu / firmware boot menu):
What failed:
```
