# Tested laptops: installing next to Windows

**No Nizho install is recorded on real hardware.** The two laptops below were installed with
**ArkaOS** images, the project Nizho comes from. They say something about the installer's approach
and about these two machines. They are not a Nizho test, and they do not mean Nizho works on these
or any other laptops.

This page is about installing to the internal disk. Booting from a USB stick and what worked
afterwards is in [HARDWARE.md](HARDWARE.md).

## Recorded installs

| Laptop | Image | Date | Secure Boot | What was done |
| --- | --- | --- | --- | --- |
| Nokia laptop, Intel Core i5-10210U | ArkaOS, not Nizho | 2026-11-21 | On | Dual boot with Windows |
| HP Victus, Intel Raptor Lake, NVIDIA RTX 3050 | ArkaOS, not Nizho | 2026-12-11 | Not recorded | Dual boot with Windows |

Both are the project's own notes of one install each. Hardware reports (`nizho-hwreport`) were not
collected.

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
