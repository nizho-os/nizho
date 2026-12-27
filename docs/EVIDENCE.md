# Evidence

How Nizho documents say what is true, and where each claim stands today.

Nizho began as a copy of ArkaOS and was renamed on 2026-11-01 (commit `d3dd912`). The rename
changed names inside older documents too, so an old record can say "Nizho" about a test that
ran on an ArkaOS build. This file is the rule for telling the two apart.

## The convention

Every claim about a feature carries one status, one test kind and one build family.

**Status** (pick one):

| Status | Meaning |
|---|---|
| Implemented and verified on Nizho | Seen working in a booted image built from the Nizho tree. The record says what was observed. |
| Implemented but not tested | The code is in the tree. No test of it in a booted Nizho image is recorded. |
| Inherited from ArkaOS | The code came with the copy and its recorded tests ran on ArkaOS builds. |
| Experimental prototype | It exists to learn from and is not part of the shipped image. |
| Documented but not implemented | A document describes it and the code does not exist. |
| Planned | Intended work with no code and no date. |

**Test kind** (the strongest one that is recorded):

| Kind | Meaning |
|---|---|
| unit test | A test inside the source, run with the language's test tool. |
| script test in CI | A script under `scripts/` or beside a tool, run by the Source checks workflow. |
| VM boot | Seen in a booted virtual machine. |
| real hardware | Seen on a physical computer, which the record names. |

A unit test or a script test says the code behaves as written. It says nothing about a booted
image. A VM boot says nothing about real hardware.

**Build family**: Nizho or ArkaOS. A test belongs to ArkaOS when its image was built from a
commit before `d3dd912`, whatever name the document now uses.

## The rule

A result recorded on an ArkaOS build is never reported as a Nizho result. It may be cited as
"Inherited from ArkaOS" with its date. It becomes a Nizho result only when the test is run
again on a Nizho image and recorded.

"Verified" covers only what the record says was observed. If the record says a screen showed
"Configured", the claim is that the screen showed it.

## How to record a result

Add a dated section to [TEST-LOG.md](TEST-LOG.md) with these five things:

1. The date.
2. The image: the commit it was built from, or the CI run id. Write "not recorded" if there is none.
3. Where it ran: a VM (say which kind) or real hardware (name the machine).
4. What was observed.
5. What was not observed or not tried.

A result without the fifth item is incomplete.

## Status of the ten main claims

Taken from [TEST-LOG.md](TEST-LOG.md), [RELEASE-VALIDATION.md](RELEASE-VALIDATION.md),
[FEATURES.md](FEATURES.md), [BACKUP.md](BACKUP.md) and the [README](../README.md) on 2026-11-10, and brought up to
date on 2026-12-27. Test builds of Nizho, newer than the public image, have run on two laptops: a Nokia
since 2026-12-23 (commit `9e8abd5`) and an HP Victus 15 from 2026-12-25 to 2026-12-27 (commit `f404c1f`, from a USB stick).
The table says which rows that covers.

| Claim | Status | Test kind | Build family | Observed | Not observed |
|---|---|---|---|---|---|
| Automatic rollback after a broken update | Implemented and verified on Nizho (failed check, in a VM); inherited from ArkaOS (the rest) | VM boot (Nizho 2026-12-23, commit `27c4db3`; ArkaOS 2026-10-11), real hardware (one Nokia laptop, ArkaOS, 2026-10-12) | Nizho and ArkaOS | On Nizho in a VM: a start-up check made to fail, three starts, then a return to the earlier image; files unchanged; a good update stayed. On ArkaOS: the same in a VM and on the one laptop, and in a VM an update that could not start. | Any rollback with the public image itself, or on a laptop with Nizho. On a Nizho image, an update that fails before the system starts. |
| Signed updates | Implemented and verified on Nizho | VM boot (Nizho 2026-12-22 and 2026-12-23, commit `27c4db3`; ArkaOS 2026-10-17) | Nizho and ArkaOS | On Nizho, an image without a signature and an image signed with another key were both refused and nothing was installed. An image signed with a key the system trusts installed and booted. The same was seen on ArkaOS. On the HP Victus 15 (2026-12-25) one update to a test build installed, after our test key had been allowed by hand. | A refused update on real hardware. An update from the public address on real hardware. On the Nizho tree, `scripts/test-signing.py` runs in CI and the Stick image workflow runs `cosign verify` before it writes a disk. |
| Installer ISO with disk encryption | Implemented and verified on Nizho | real hardware (one Nokia laptop, 2026-12-23), VM boot (2026-12-22) | Nizho | On the laptop: install next to Windows with Secure Boot on, both systems start, the PIN and the recovery key opened the disk, setup, desktop. In CI, virtual machines with eight made-up disk layouts: seven installs, and one layout that must be refused. | A second laptop. BitLocker turned on. Using a whole disk on real hardware. The start order had to be set by hand on the laptop. |
| Read-only root (composefs) | Implemented and verified on Nizho | real hardware (one Nokia laptop, 2026-12-23) | Nizho | `/usr` was read-only on the laptop. On 2026-11-01, on an ArkaOS build, the root refused fs-verity, so no file contents are checked by digest. | An attempt to change system files as an administrator. |
| `nizhod` applies and re-checks the privacy settings | Implemented and verified on Nizho | real hardware (one Nokia laptop, 2026-12-23), VM boot (2026-11-09) | Nizho | In the VM the status pill read "Privacy: 6 of 6 settings in place" and the dashboard listed six rows as "Configured". On the laptop, on a real Wi-Fi network, encrypted DNS, the made-up Wi-Fi address, the computer name and the firewall zone were each read with system tools. | A setting being put back after something changed it. Temporary IPv6 addresses in use: the laptop's network had no IPv6. Other networks. |
| Browser sandbox | Implemented and verified on Nizho (some checks); inherited from ArkaOS (the rest) | real hardware (one Nokia laptop, 2026-12-23), VM boot ([PHASE4-SANDBOX.md](PHASE4-SANDBOX.md)) | Nizho and ArkaOS | On the laptop: inside the sandbox the home folder showed only Downloads, the profile and the cache, and NetworkManager's folder and the system bus were not there. On ArkaOS: the earlier checks in that file. | All of the isolation checks repeated on a Nizho image. On the Nizho tree, `scripts/test-firefox-wrapper.py` runs in CI, and on 2026-11-09 the dashboard row "Sandboxed browser" read "Configured". |
| Setup wizard | Implemented and verified on Nizho | real hardware (one Nokia laptop, 2026-12-23), VM boot (2026-12-22) | Nizho | In the VM 11 steps, then sign-in. On the laptop it made the account and the desktop came up. On an ArkaOS build (2026-11-01) all 9 pages of that time. | Each page and each choice on its own. Languages and keyboards other than the ones used in these runs. |
| Dock and launcher | Inherited from ArkaOS | VM boot (2026-10-18, 2026-10-20) | ArkaOS | The tests listed in the test log's README table. | Either one tested on a Nizho image beyond appearing on the desktop. Real monitors and a real touchpad. |
| Convert tools (format wheel, edit, make smaller) | Inherited from ArkaOS | VM boot (2026-10-19 to 2026-11-01) | ArkaOS | The conversions listed in the test log. `scripts/test-nizho-convert.py` and `scripts/test-wheel-formats.py` exist on the Nizho tree. | On a Nizho image, anything beyond the six conversions run on the Nokia laptop on 2026-12-23. Most sound and video formats. |
| Backup | Implemented but not tested | unit test (`backup/test_nizho_backup.py`, in CI) | Nizho | On 2026-11-09 the Settings page and `nizho-backup` were loaded by hand into a Nizho VM. Set up, back up and restore a file worked to a folder on the VM's own disk. | The tool as built into an image. A real external drive. Real hardware. |

When a row changes, change it here and add the record to the test log in the same commit.
